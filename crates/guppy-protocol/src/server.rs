use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use percent_encoding::percent_decode_str;
use tokio::net::UdpSocket;
use url::Url;

use super::packet::{ClientDatagram, encode_continuation, encode_first, parse_client_datagram};
use super::{GuppyResponse, MAX_REQUEST_BYTES, MAX_SEQ, MIN_SEQ};

#[derive(Debug, Clone)]
pub struct Request {
    pub url: Url,
    pub path: String,
    pub input: Option<String>,
    pub peer: SocketAddr,
}

pub trait Handler: Send + Sync + 'static {
    fn handle(&self, request: Request) -> impl Future<Output = GuppyResponse> + Send;
}

impl<F, Fut> Handler for F
where
    F: Fn(Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = GuppyResponse> + Send,
{
    fn handle(&self, request: Request) -> impl Future<Output = GuppyResponse> + Send {
        self(request)
    }
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub chunk_size: usize,
    pub window: usize,
    pub retransmit_after: Duration,
    pub session_timeout: Duration,
    pub max_sessions: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            chunk_size: 512,
            window: 16,
            retransmit_after: Duration::from_millis(500),
            session_timeout: Duration::from_secs(30),
            max_sessions: 1024,
        }
    }
}

struct Session {
    packets: Vec<(u32, Vec<u8>)>,
    next_unsent: usize,
    unacked: BTreeSet<u32>,
    last_send: Instant,
    created: Instant,
    done_at: Option<Instant>,
}

const DONE_LINGER: Duration = Duration::from_secs(5);

pub async fn serve(
    socket: UdpSocket,
    handler: impl Handler,
    config: ServerConfig,
    shutdown: impl Future<Output = ()>,
) -> std::io::Result<()> {
    run_until_shutdown(serve_loop(socket, handler, config), shutdown).await
}

async fn run_until_shutdown(
    operation: impl Future<Output = std::io::Result<()>>,
    shutdown: impl Future<Output = ()>,
) -> std::io::Result<()> {
    tokio::select! {
        biased;
        _ = shutdown => Ok(()),
        result = operation => result,
    }
}

async fn serve_loop(
    socket: UdpSocket,
    handler: impl Handler,
    config: ServerConfig,
) -> std::io::Result<()> {
    let mut sessions: HashMap<SocketAddr, Session> = HashMap::new();
    let mut buffer = vec![0u8; 65_536];
    let mut tick = tokio::time::interval(config.retransmit_after / 2);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let now = Instant::now();
                sessions.retain(|_, session| {
                    let expired = now.duration_since(session.created) > config.session_timeout;
                    let lingered = session
                        .done_at
                        .is_some_and(|done| now.duration_since(done) > DONE_LINGER);
                    !(expired || lingered)
                });
                for (peer, session) in sessions.iter_mut() {
                    if session.done_at.is_none()
                        && now.duration_since(session.last_send) >= config.retransmit_after
                    {
                        retransmit(&socket, *peer, session).await;
                    }
                }
            }
            received = socket.recv_from(&mut buffer) => {
                let (count, peer) = match received {
                    Ok(received) => received,
                    Err(error) => {
                        log::warn!("guppy: recv failed: {error}");
                        continue;
                    }
                };
                if count > MAX_REQUEST_BYTES {
                    continue;
                }
                let datagram = match parse_client_datagram(&buffer[..count]) {
                    Ok(datagram) => datagram,
                    Err(error) => {
                        log::debug!("guppy: ignoring malformed datagram from {peer}: {error}");
                        continue;
                    }
                };
                match datagram {
                    ClientDatagram::Ack(seq) => {
                        if let Some(session) = sessions.get_mut(&peer) {
                            acknowledge(&socket, peer, session, seq, &config).await;
                        }
                    }
                    ClientDatagram::Request(line) => {
                        if sessions.contains_key(&peer) {
                            continue;
                        }
                        if sessions.len() >= config.max_sessions {
                            log::warn!("guppy: session limit reached; dropping request from {peer}");
                            continue;
                        }
                        let Some(request) = parse_request(&line, peer) else {
                            let _ = socket.send_to(b"4 Malformed request URL.\r\n", peer).await;
                            continue;
                        };
                        let response = handler.handle(request).await;
                        match response {
                            GuppyResponse::Success { mime, body } => {
                                let mut session = build_session(&mime, &body, config.chunk_size);
                                open_window(&socket, peer, &mut session, &config).await;
                                sessions.insert(peer, session);
                            }
                            GuppyResponse::Prompt { text } => {
                                let _ = socket.send_to(format!("1 {text}\r\n").as_bytes(), peer).await;
                            }
                            GuppyResponse::Redirect { target } => {
                                let _ = socket.send_to(format!("3 {target}\r\n").as_bytes(), peer).await;
                            }
                            GuppyResponse::Error { message } => {
                                let _ = socket.send_to(format!("4 {message}\r\n").as_bytes(), peer).await;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn parse_request(line: &str, peer: SocketAddr) -> Option<Request> {
    let url = Url::parse(line.trim()).ok()?;
    if url.scheme() != "guppy" {
        return None;
    }
    let path = if url.path().is_empty() {
        "/".to_string()
    } else {
        url.path().to_string()
    };
    let input = url
        .query()
        .map(|query| percent_decode_str(query).decode_utf8_lossy().into_owned());
    Some(Request {
        url,
        path,
        input,
        peer,
    })
}

fn build_session(mime: &str, body: &[u8], chunk_size: usize) -> Session {
    let chunk_size = chunk_size.max(1);
    let continuation_count = if body.len() > chunk_size {
        body.len().div_ceil(chunk_size) - 1
    } else {
        0
    };
    let total_packets = 1 + continuation_count as u32 + 1;
    let first_seq = random_seq(total_packets);

    let mut packets = Vec::with_capacity(total_packets as usize);
    let first_chunk = &body[..body.len().min(chunk_size)];
    packets.push((first_seq, encode_first(first_seq, mime, first_chunk)));
    let mut seq = first_seq;
    let mut offset = first_chunk.len();
    while offset < body.len() {
        seq += 1;
        let end = (offset + chunk_size).min(body.len());
        packets.push((seq, encode_continuation(seq, &body[offset..end])));
        offset = end;
    }
    packets.push((seq + 1, encode_continuation(seq + 1, &[])));

    Session {
        packets,
        next_unsent: 0,
        unacked: BTreeSet::new(),
        last_send: Instant::now(),
        created: Instant::now(),
        done_at: None,
    }
}

fn random_seq(total_packets: u32) -> u32 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0),
    );
    let span = MAX_SEQ - total_packets - MIN_SEQ;
    MIN_SEQ + (hasher.finish() % u64::from(span)) as u32
}

async fn open_window(
    socket: &UdpSocket,
    peer: SocketAddr,
    session: &mut Session,
    config: &ServerConfig,
) {
    while session.unacked.len() < config.window && session.next_unsent < session.packets.len() {
        let (seq, wire) = &session.packets[session.next_unsent];
        if socket.send_to(wire, peer).await.is_err() {
            break;
        }
        session.unacked.insert(*seq);
        session.next_unsent += 1;
    }
    session.last_send = Instant::now();
}

async fn acknowledge(
    socket: &UdpSocket,
    peer: SocketAddr,
    session: &mut Session,
    seq: u32,
    config: &ServerConfig,
) {
    session.unacked.remove(&seq);
    if session.next_unsent == session.packets.len() && session.unacked.is_empty() {
        if session.done_at.is_none() {
            session.done_at = Some(Instant::now());
        }
        return;
    }
    open_window(socket, peer, session, config).await;
}

async fn retransmit(socket: &UdpSocket, peer: SocketAddr, session: &mut Session) {
    let unacked: Vec<u32> = session.unacked.iter().copied().collect();
    for seq in unacked {
        if let Ok(index) = session
            .packets
            .binary_search_by_key(&seq, |(packet_seq, _)| *packet_seq)
        {
            let _ = socket.send_to(&session.packets[index].1, peer).await;
        }
    }
    session.last_send = Instant::now();
}

#[derive(Debug, Clone)]
pub struct FileHandler {
    root: PathBuf,
}

impl FileHandler {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn resolve(&self, request_path: &str) -> Option<PathBuf> {
        let decoded = percent_decode_str(request_path).decode_utf8().ok()?;
        let mut resolved = self.root.clone();
        for segment in decoded.split('/') {
            match segment {
                "" | "." => continue,
                ".." => return None,
                segment if segment.contains(['\\', ':']) => return None,
                segment => resolved.push(segment),
            }
        }
        if decoded.ends_with('/') {
            resolved.push("index.gmi");
        }
        Some(resolved)
    }
}

fn mime_for(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "gmi" | "gemini" => "text/gemini",
        "txt" | "" => "text/plain",
        "md" => "text/markdown",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

impl Handler for FileHandler {
    async fn handle(&self, request: Request) -> GuppyResponse {
        let Some(mut path) = self.resolve(&request.path) else {
            return GuppyResponse::Error {
                message: "Bad path.".to_string(),
            };
        };
        if path.is_dir() {
            path.push("index.gmi");
        }
        match tokio::fs::read(&path).await {
            Ok(body) => GuppyResponse::Success {
                mime: mime_for(&path).to_string(),
                body,
            },
            Err(_) => GuppyResponse::Error {
                message: format!("{} not found", request.path),
            },
        }
    }
}

#[cfg(test)]
#[path = "server_shutdown_tests.rs"]
mod server_shutdown_tests;

#[cfg(test)]
mod tests;
