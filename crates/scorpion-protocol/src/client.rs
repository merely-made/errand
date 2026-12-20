use std::io;
use std::time::Duration;

#[cfg(test)]
use tokio::io::AsyncReadExt;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::request::Request;
use crate::response::{Header, ResponseError};
use crate::{DEFAULT_PORT, MAX_REQUEST_LINE};

mod body;
use body::read_response_inner;

#[derive(Debug)]
pub enum ClientError {
    TimedOut,
    InvalidTimeout,
    Io(io::Error),
    Response(ResponseError),
    Url(String),
    BodyTooLarge {
        declared: u64,
        limit: u64,
    },
    Truncated {
        declared: u64,
        received: u64,
    },
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimedOut => write!(f, "scorpion: operation deadline expired"),
            Self::InvalidTimeout => write!(f, "scorpion: operation timeout is too large"),
            Self::Io(error) => write!(f, "scorpion: {error}"),
            Self::Response(error) => write!(f, "scorpion: {error}"),
            Self::Url(detail) => write!(f, "scorpion: {detail}"),
            Self::BodyTooLarge { declared, limit } => write!(
                f,
                "scorpion: body requires at least {declared} bytes, over the {limit}-byte limit"
            ),
            Self::Truncated { declared, received } => write!(
                f,
                "scorpion: server declared {declared} bytes but sent {received}"
            ),
        }
    }
}

impl std::error::Error for ClientError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Response(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ResponseError> for ClientError {
    fn from(error: ResponseError) -> Self {
        Self::Response(error)
    }
}

#[derive(Clone, Debug)]
pub struct Response {
    pub header: Header,
    pub body: Vec<u8>,
}

impl Response {
    pub fn text(&self) -> Option<&str> {
        core::str::from_utf8(&self.body).ok()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_body: u64,
    pub max_header: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_body: 32 * 1024 * 1024,
            max_header: MAX_REQUEST_LINE,
        }
    }
}

pub const DEFAULT_OPERATION_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub limits: Limits,
    pub operation_timeout: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            operation_timeout: DEFAULT_OPERATION_TIMEOUT,
        }
    }
}

pub(crate) fn deadline_after(timeout: Duration) -> Result<tokio::time::Instant, ClientError> {
    if timeout.is_zero() {
        return Err(ClientError::TimedOut);
    }
    tokio::time::Instant::now()
        .checked_add(timeout)
        .ok_or(ClientError::InvalidTimeout)
}

pub(crate) async fn within_deadline<T>(
    deadline: tokio::time::Instant,
    operation: impl std::future::Future<Output = Result<T, ClientError>>,
) -> Result<T, ClientError> {
    if tokio::time::Instant::now() >= deadline {
        return Err(ClientError::TimedOut);
    }
    let result = tokio::time::timeout_at(deadline, operation)
        .await
        .map_err(|_| ClientError::TimedOut)?;
    if tokio::time::Instant::now() >= deadline {
        return Err(ClientError::TimedOut);
    }
    result
}

pub async fn exchange<S>(
    stream: &mut S,
    request: &Request,
    limits: Limits,
) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    exchange_with_options(
        stream,
        request,
        Options {
            limits,
            ..Options::default()
        },
    )
    .await
}

pub async fn exchange_with_options<S>(
    stream: &mut S,
    request: &Request,
    options: Options,
) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let deadline = deadline_after(options.operation_timeout)?;
    exchange_until(stream, request, options.limits, deadline).await
}

pub async fn exchange_until<S>(
    stream: &mut S,
    request: &Request,
    limits: Limits,
    deadline: tokio::time::Instant,
) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    within_deadline(deadline, exchange_inner(stream, request, limits)).await
}

async fn exchange_inner<S>(
    stream: &mut S,
    request: &Request,
    limits: Limits,
) -> Result<Response, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    stream.write_all(&request.to_wire()).await?;
    stream.flush().await?;
    let range = match &request.parameter {
        crate::request::Parameter::Range(range) => Some(*range),
        _ => None,
    };
    read_response_inner(stream, limits, range).await
}

pub async fn read_response<S>(
    stream: &mut S,
    limits: Limits,
    requested_range: Option<crate::request::Range>,
) -> Result<Response, ClientError>
where
    S: AsyncRead + Unpin,
{
    read_response_with_options(
        stream,
        Options {
            limits,
            ..Options::default()
        },
        requested_range,
    )
    .await
}

pub async fn read_response_with_options<S>(
    stream: &mut S,
    options: Options,
    requested_range: Option<crate::request::Range>,
) -> Result<Response, ClientError>
where
    S: AsyncRead + Unpin,
{
    let deadline = deadline_after(options.operation_timeout)?;
    read_response_until(stream, options.limits, requested_range, deadline).await
}

pub async fn read_response_until<S>(
    stream: &mut S,
    limits: Limits,
    requested_range: Option<crate::request::Range>,
    deadline: tokio::time::Instant,
) -> Result<Response, ClientError>
where
    S: AsyncRead + Unpin,
{
    within_deadline(
        deadline,
        read_response_inner(stream, limits, requested_range),
    )
    .await
}

pub async fn fetch(request: &Request, limits: Limits) -> Result<Response, ClientError> {
    fetch_with_options(
        request,
        Options {
            limits,
            ..Options::default()
        },
    )
    .await
}

pub async fn fetch_with_options(
    request: &Request,
    options: Options,
) -> Result<Response, ClientError> {
    let (host, port) = authority(&request.url)?;
    if !request
        .url
        .split(':')
        .next()
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(crate::SCHEME))
    {
        return Err(ClientError::Url(
            "plain TCP fetch requires scorpion://; use the TLS carrier for scorpions://".into(),
        ));
    }
    let deadline = deadline_after(options.operation_timeout)?;
    within_deadline(deadline, async {
        let mut stream = TcpStream::connect((host.as_str(), port)).await?;
        exchange_inner(&mut stream, request, options.limits).await
    })
    .await
}

#[cfg(test)]
#[path = "deadline_tests.rs"]
mod deadline_tests;

pub fn authority(url: &str) -> Result<(String, u16), ClientError> {
    let parsed = url::Url::parse(url).map_err(|error| ClientError::Url(error.to_string()))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| ClientError::Url(format!("{url} names no host")))?
        .to_string();
    Ok((host, parsed.port().unwrap_or(DEFAULT_PORT)))
}

#[cfg(test)]
mod tests;
