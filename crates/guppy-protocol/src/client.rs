use std::collections::BTreeMap;
use std::time::Duration;

use tokio::net::UdpSocket;
use url::Url;

use super::packet::{Packet, encode_ack, parse_packet};
use super::{GUPPY_PORT, GuppyResponse, MAX_REQUEST_BYTES};

#[derive(Debug, Clone)]
pub struct FetchOptions {
    pub timeout: Duration,
    pub retransmit_after: Duration,
    pub max_body: usize,
    pub max_request_bytes: usize,
    pub max_header_line_bytes: usize,
    pub connect_addr: Option<std::net::SocketAddr>,
}

impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            retransmit_after: Duration::from_secs(1),
            max_body: 16 * 1024 * 1024,
            max_request_bytes: MAX_REQUEST_BYTES,
            max_header_line_bytes: 4096,
            connect_addr: None,
        }
    }
}

#[derive(Debug)]
pub enum ClientError {
    BadUrl(String),
    RequestTooLong {
        request_bytes: usize,
        max: usize,
    },
    Io(String),
    Timeout,
    Protocol(String),
    BodyTooLarge {
        max: usize,
    },
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadUrl(message) => write!(formatter, "bad guppy URL: {message}"),
            Self::RequestTooLong { request_bytes, max } => write!(
                formatter,
                "guppy request is {request_bytes} bytes (max {max})"
            ),
            Self::Io(message) => write!(formatter, "guppy IO error: {message}"),
            Self::Timeout => write!(formatter, "guppy transaction timed out"),
            Self::Protocol(message) => write!(formatter, "guppy protocol error: {message}"),
            Self::BodyTooLarge { max } => {
                write!(formatter, "guppy response exceeds {max} bytes")
            }
        }
    }
}

impl std::error::Error for ClientError {}

pub async fn fetch(url: &str, options: &FetchOptions) -> Result<GuppyResponse, ClientError> {
    tokio::time::timeout(options.timeout, async {
        let parsed = Url::parse(url).map_err(|error| ClientError::BadUrl(error.to_string()))?;
        if parsed.scheme() != "guppy" {
            return Err(ClientError::BadUrl(format!(
                "expected guppy:// scheme, got {}://",
                parsed.scheme()
            )));
        }
        let host = parsed
            .host_str()
            .ok_or_else(|| ClientError::BadUrl("URL has no host".to_string()))?;
        let port = parsed.port().unwrap_or(GUPPY_PORT);

        let max = MAX_REQUEST_BYTES.min(options.max_request_bytes);
        if url.len().saturating_add(2) > max {
            return Err(ClientError::RequestTooLong {
                request_bytes: url.len().saturating_add(2),
                max,
            });
        }
        let request = format!("{url}\r\n");
        if request.len() > max {
            return Err(ClientError::RequestTooLong {
                request_bytes: request.len(),
                max,
            });
        }

        let socket = UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|error| ClientError::Io(format!("bind: {error}")))?;
        match options.connect_addr {
            Some(addr) => socket.connect(addr).await,
            None => socket.connect((host, port)).await,
        }
        .map_err(|error| ClientError::Io(format!("connect: {error}")))?;

        transact(&socket, &request, options).await
    })
    .await
    .map_err(|_| ClientError::Timeout)?
}

struct Reassembly {
    first_seq: u32,
    mime: String,
    chunks: BTreeMap<u32, Vec<u8>>,
    contiguous_end: u32,
    buffered: usize,
    eof_seq: Option<u32>,
}

impl Reassembly {
    fn insert(&mut self, seq: u32, data: Vec<u8>, max: usize) -> Result<(), ClientError> {
        if !self.chunks.contains_key(&seq) {
            if data.len() > max.saturating_sub(self.buffered) {
                return Err(ClientError::BodyTooLarge { max });
            }
            self.buffered += data.len();
            self.chunks.insert(seq, data);
        }
        while self
            .contiguous_end
            .checked_add(1)
            .is_some_and(|next| self.chunks.contains_key(&next))
        {
            self.contiguous_end += 1;
        }
        Ok(())
    }

    fn complete(&self) -> bool {
        self.contiguous_end
            .checked_add(1)
            .is_some_and(|next| self.eof_seq == Some(next))
    }

    fn into_response(self) -> GuppyResponse {
        let mut body = Vec::with_capacity(self.buffered);
        for (_, chunk) in self.chunks {
            body.extend_from_slice(&chunk);
        }
        GuppyResponse::Success {
            mime: self.mime,
            body,
        }
    }
}

async fn transact(
    socket: &UdpSocket,
    request: &str,
    options: &FetchOptions,
) -> Result<GuppyResponse, ClientError> {
    let send = |bytes: Vec<u8>| async move {
        socket
            .send(&bytes)
            .await
            .map_err(|error| ClientError::Io(format!("send: {error}")))
    };

    send(request.as_bytes().to_vec()).await?;

    let mut state: Option<Reassembly> = None;
    let mut buffer = vec![0u8; 65_536];

    loop {
        if let Some(reassembly) = &state {
            if reassembly.complete() {
                return Ok(state.take().expect("checked").into_response());
            }
            if reassembly.buffered > options.max_body {
                return Err(ClientError::BodyTooLarge {
                    max: options.max_body,
                });
            }
        }

        let received =
            tokio::time::timeout(options.retransmit_after, socket.recv(&mut buffer)).await;
        let count = match received {
            Ok(Ok(count)) => count,
            Ok(Err(error)) => return Err(ClientError::Io(format!("recv: {error}"))),
            Err(_) => {
                match &state {
                    None => {
                        send(request.as_bytes().to_vec()).await?;
                    }
                    Some(reassembly) => {
                        send(encode_ack(reassembly.contiguous_end)).await?;
                        if let Some(eof) = reassembly.eof_seq {
                            send(encode_ack(eof)).await?;
                        }
                    }
                }
                continue;
            }
        };

        if let Some(split) = buffer[..count].windows(2).position(|w| w == b"\r\n") {
            if split + 2 > options.max_header_line_bytes {
                return Err(ClientError::Protocol(
                    "packet header exceeds configured limit".into(),
                ));
            }
        } else if count > options.max_header_line_bytes {
            return Err(ClientError::Protocol(
                "packet header exceeds configured limit".into(),
            ));
        }
        let packet = match parse_packet(&buffer[..count]) {
            Ok(packet) => packet,
            Err(error) => {
                log::debug!("guppy: ignoring malformed packet: {error}");
                continue;
            }
        };

        match packet {
            Packet::Prompt { text } if state.is_none() => {
                return Ok(GuppyResponse::Prompt { text });
            }
            Packet::Redirect { target } if state.is_none() => {
                return Ok(GuppyResponse::Redirect { target });
            }
            Packet::Error { message } if state.is_none() => {
                return Ok(GuppyResponse::Error { message });
            }
            Packet::Prompt { .. } | Packet::Redirect { .. } | Packet::Error { .. } => {}
            Packet::First { seq, mime, data } => {
                if state.is_none() {
                    if seq == u32::MAX {
                        return Err(ClientError::Protocol("sequence has no room for EOF".into()));
                    }
                    let mut reassembly = Reassembly {
                        first_seq: seq,
                        mime,
                        chunks: BTreeMap::new(),
                        contiguous_end: seq,
                        buffered: 0,
                        eof_seq: None,
                    };
                    reassembly.insert(seq, data, options.max_body)?;
                    state = Some(reassembly);
                }
                send(encode_ack(seq)).await?;
            }
            Packet::Continuation { seq, data } => {
                let Some(reassembly) = &mut state else {
                    continue;
                };
                if seq <= reassembly.first_seq {
                    continue;
                }
                if data.is_empty() {
                    if reassembly.chunks.range(seq..).next().is_some() {
                        return Err(ClientError::Protocol("EOF precedes received data".into()));
                    }
                    reassembly.eof_seq = Some(seq);
                } else {
                    if reassembly.eof_seq.is_some_and(|eof| seq >= eof) || seq == u32::MAX {
                        return Err(ClientError::Protocol("data lies beyond EOF".into()));
                    }
                    reassembly.insert(seq, data, options.max_body)?;
                }
                send(encode_ack(seq)).await?;
            }
        }
    }
}
