use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use url::Url;

#[cfg(feature = "client-tls")]
mod connection;
#[cfg(feature = "tls")]
pub(crate) use connection::tofu_connect_inner;
#[cfg(feature = "client-tls")]
pub use connection::{
    fetch, fetch_url, fetch_url_over, fetch_url_streaming, fetch_url_streaming_with_identity,
    fetch_url_streaming_with_options, fetch_url_streaming_with_trust, fetch_url_with_identity,
    fetch_url_with_options, tofu_connect, tofu_connect_with_trust,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchOptions {
    pub timeout: std::time::Duration,
    pub max_request_bytes: usize,
    pub max_header_line_bytes: usize,
    pub max_body_bytes: usize,
}
impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            timeout: std::time::Duration::from_secs(30),
            max_request_bytes: 1024,
            max_header_line_bytes: 1024,
            max_body_bytes: 64 * 1024 * 1024,
        }
    }
}

pub const DEFAULT_PORT: u16 = 1965;

const MAX_REQUEST: usize = 1024;

const MAX_RESPONSE_HEADER: usize = 1024;

#[cfg(feature = "client-tls")]
#[derive(Clone, Copy)]
pub struct ClientIdentity<'a> {
    pub certificate_der: &'a [u8],
    pub private_key_pkcs8_der: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Input,
    Success,
    Redirect,
    TemporaryFailure,
    PermanentFailure,
    CertificateRequired,
}

impl Status {
    pub fn from_code(code: u8) -> Option<Self> {
        match code / 10 {
            1 => Some(Self::Input),
            2 => Some(Self::Success),
            3 => Some(Self::Redirect),
            4 => Some(Self::TemporaryFailure),
            5 => Some(Self::PermanentFailure),
            6 => Some(Self::CertificateRequired),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: Status,
    pub code: u8,
    pub meta: String,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponseHead {
    pub status: Status,
    pub code: u8,
    pub meta: String,
}

impl ResponseHead {
    pub fn mime(&self) -> Option<&str> {
        if self.status != Status::Success {
            return None;
        }
        let mime = self.meta.split(';').next().unwrap_or("").trim();
        (!mime.is_empty()).then_some(mime)
    }
}

impl Response {
    pub fn mime(&self) -> Option<&str> {
        if self.status != Status::Success {
            return None;
        }
        let mime = self.meta.split(';').next().unwrap_or("").trim();
        (!mime.is_empty()).then_some(mime)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientError {
    BadUrl(String),
    Connect(String),
    Io(String),
    Timeout,
    Protocol(String),
    CertificateChanged {
        host: String,
        pinned: String,
        seen: String,
    },
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadUrl(m) => write!(f, "bad url: {m}"),
            Self::Connect(m) => write!(f, "connect: {m}"),
            Self::Io(m) => write!(f, "io: {m}"),
            Self::Timeout => write!(f, "exchange timed out"),
            Self::Protocol(m) => write!(f, "protocol: {m}"),
            Self::CertificateChanged { host, pinned, seen } => write!(
                f,
                "certificate for {host} changed: pinned {pinned}, saw {seen}"
            ),
        }
    }
}

impl std::error::Error for ClientError {}

pub async fn exchange<S>(url: &Url, stream: &mut S) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    exchange_streaming(url, stream, |_, _| {}).await
}

pub async fn exchange_streaming<S, F>(
    url: &Url,
    stream: &mut S,
    on_chunk: F,
) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(&ResponseHead, &[u8]),
{
    exchange_streaming_with_options(url, stream, &FetchOptions::default(), on_chunk).await
}

pub async fn exchange_with_options<S>(
    url: &Url,
    stream: &mut S,
    options: &FetchOptions,
) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    exchange_streaming_with_options(url, stream, options, |_, _| {}).await
}

pub async fn exchange_streaming_with_options<S, F>(
    url: &Url,
    stream: &mut S,
    options: &FetchOptions,
    on_chunk: F,
) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(&ResponseHead, &[u8]),
{
    tokio::time::timeout(options.timeout, async {
        let max = options.max_request_bytes.min(MAX_REQUEST);
        if url.as_str().len().saturating_add(2) > max {
            return Err(ClientError::Protocol(format!(
                "request exceeds {max} bytes"
            )));
        }
        let request = format!("{url}\r\n");
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| ClientError::Io(e.to_string()))?;
        read_response_streaming(stream, options, on_chunk).await
    })
    .await
    .map_err(|_| ClientError::Timeout)?
}

pub(crate) async fn read_response_streaming<S, F>(
    stream: &mut S,
    options: &FetchOptions,
    mut on_chunk: F,
) -> Result<Response, ClientError>
where
    S: AsyncRead + Unpin,
    F: FnMut(&ResponseHead, &[u8]),
{
    let max = options.max_header_line_bytes.min(MAX_RESPONSE_HEADER);
    let mut header = Vec::new();
    loop {
        let mut byte = [0];
        if stream
            .read(&mut byte)
            .await
            .map_err(|e| ClientError::Io(e.to_string()))?
            == 0
        {
            return Err(ClientError::Protocol("response header has no CRLF".into()));
        }
        if header.len() == max {
            return Err(ClientError::Protocol(format!(
                "response header exceeds {max} bytes"
            )));
        }
        header.push(byte[0]);
        if header.ends_with(b"\r\n") {
            break;
        }
    }
    let head = parse_response_head(&header[..header.len() - 2])?;
    let mut body = Vec::new();
    if head.status == Status::Success {
        let mut chunk = [0; 16 * 1024];
        loop {
            let count = stream
                .read(&mut chunk)
                .await
                .map_err(|e| ClientError::Io(e.to_string()))?;
            if count == 0 {
                break;
            }
            if count > options.max_body_bytes.saturating_sub(body.len()) {
                return Err(ClientError::Protocol(format!(
                    "response body exceeds {} bytes",
                    options.max_body_bytes
                )));
            }
            on_chunk(&head, &chunk[..count]);
            body.extend_from_slice(&chunk[..count]);
        }
    }
    Ok(Response {
        status: head.status,
        code: head.code,
        meta: head.meta,
        body,
    })
}

pub fn parse_response(raw: &[u8]) -> Result<Response, ClientError> {
    let split = raw
        .windows(2)
        .position(|w| w == b"\r\n")
        .ok_or_else(|| ClientError::Protocol("response header has no CRLF".into()))?;
    let body = raw[split + 2..].to_vec();
    let head = parse_response_head(&raw[..split])?;
    Ok(Response {
        status: head.status,
        code: head.code,
        meta: head.meta,
        body: if head.status == Status::Success {
            body
        } else {
            Vec::new()
        },
    })
}

fn parse_response_head(header: &[u8]) -> Result<ResponseHead, ClientError> {
    let header = std::str::from_utf8(header)
        .map_err(|_| ClientError::Protocol("response header is not UTF-8".into()))?;
    let bytes = header.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_digit() || !bytes[1].is_ascii_digit() {
        return Err(ClientError::Protocol(format!(
            "bad gemini status: {header:?}"
        )));
    }
    let code = (bytes[0] - b'0') * 10 + (bytes[1] - b'0');
    let meta = header.get(2..).unwrap_or("").trim_start().to_string();
    let status = Status::from_code(code)
        .ok_or_else(|| ClientError::Protocol(format!("unknown gemini status class: {code}")))?;

    Ok(ResponseHead { status, code, meta })
}

#[cfg(test)]
mod tests;
