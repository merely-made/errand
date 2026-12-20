use std::time::Duration;

use tokio::net::UdpSocket;

use crate::wire::{
    Command, DecodeError, DirEntry, HEADER_LEN, MAX_PAYLOAD, parse_directory_bounded,
};
#[cfg(test)]
use crate::wire::{Direction, Header, Packet, checksum, decode, encode};

mod exchange;

pub const RESEND_AFTER: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_request_bytes: usize,
    pub max_datagram_bytes: usize,
    pub max_data_bytes: usize,
    pub max_extra_bytes: usize,
    pub max_file_bytes: usize,
    pub max_directory_bytes: usize,
    pub max_directory_entries: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_request_bytes: HEADER_LEN + MAX_PAYLOAD,
            max_datagram_bytes: HEADER_LEN + MAX_PAYLOAD * 2,
            max_data_bytes: MAX_PAYLOAD * 2,
            max_extra_bytes: MAX_PAYLOAD * 2,
            max_file_bytes: 64 * 1024 * 1024,
            max_directory_bytes: 8 * 1024 * 1024,
            max_directory_entries: 65_536,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub limits: Limits,
    pub operation_timeout: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            operation_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientError {
    Connect(String),
    Io(String),
    Protocol(String),
    Refused(String),
    TimedOut,
    OperationTimedOut,
    SessionUnusable,
    LimitExceeded {
        what: &'static str,
        max: usize,
    },
    OffsetOverflow,
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(m) => write!(f, "connect: {m}"),
            Self::Io(m) => write!(f, "io: {m}"),
            Self::Protocol(m) => write!(f, "protocol: {m}"),
            Self::Refused(m) => write!(f, "server refused: {m}"),
            Self::TimedOut => write!(f, "no reply within the retry budget"),
            Self::OperationTimedOut => write!(f, "operation timed out"),
            Self::SessionUnusable => {
                write!(f, "session has an interrupted request; reconnect required")
            }
            Self::LimitExceeded { what, max } => write!(f, "{what} exceeds configured limit {max}"),
            Self::OffsetOverflow => write!(f, "FSP block offset exceeds 32 bits"),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<DecodeError> for ClientError {
    fn from(error: DecodeError) -> Self {
        Self::Protocol(error.to_string())
    }
}

pub struct Session {
    socket: UdpSocket,
    key: u16,
    sequence: u16,
    limits: Limits,
    operation_timeout: Duration,
    in_flight: bool,
    pub attempts: u32,
    pub timeout: Duration,
}

impl Session {
    pub async fn connect(host: &str, port: Option<u16>) -> Result<Self, ClientError> {
        Self::connect_with_limits(host, port, Limits::default()).await
    }

    pub async fn connect_with_limits(
        host: &str,
        port: Option<u16>,
        limits: Limits,
    ) -> Result<Self, ClientError> {
        Self::connect_with_options(
            host,
            port,
            Options {
                limits,
                ..Options::default()
            },
        )
        .await
    }

    pub async fn connect_with_options(
        host: &str,
        port: Option<u16>,
        options: Options,
    ) -> Result<Self, ClientError> {
        let deadline = operation_deadline(options.operation_timeout)?;
        let session = tokio::time::timeout_at(deadline, async {
            check_deadline(deadline)?;
            let port = port.unwrap_or(crate::wire::DEFAULT_PORT);
            let socket = UdpSocket::bind("0.0.0.0:0")
                .await
                .map_err(|e| ClientError::Connect(e.to_string()))?;
            check_deadline(deadline)?;
            socket
                .connect((host, port))
                .await
                .map_err(|e| ClientError::Connect(format!("udp {host}:{port}: {e}")))?;
            check_deadline(deadline)?;
            Ok::<Self, ClientError>(Self {
                socket,
                key: 0,
                sequence: 1,
                limits: options.limits,
                operation_timeout: options.operation_timeout,
                in_flight: false,
                attempts: 3,
                timeout: RESEND_AFTER,
            })
        })
        .await
        .map_err(|_| ClientError::OperationTimedOut)??;
        check_deadline(deadline)?;
        Ok(session)
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    pub fn operation_timeout(&self) -> Duration {
        self.operation_timeout
    }

    pub fn set_operation_timeout(&mut self, timeout: Duration) -> Result<(), ClientError> {
        self.ensure_usable()?;
        validate_operation_timeout(timeout)?;
        self.operation_timeout = timeout;
        Ok(())
    }

    fn ensure_usable(&self) -> Result<(), ClientError> {
        if self.in_flight {
            Err(ClientError::SessionUnusable)
        } else {
            Ok(())
        }
    }

    fn start_operation(&self) -> Result<tokio::time::Instant, ClientError> {
        self.ensure_usable()?;
        operation_deadline(self.operation_timeout)
    }

    fn path_bytes(&self, path: &str) -> Result<Vec<u8>, ClientError> {
        let size = path
            .len()
            .checked_add(1)
            .ok_or(ClientError::LimitExceeded {
                what: "request",
                max: self.limits.max_request_bytes,
            })?;
        self.check_request_size(size)?;
        Ok(nul_terminated(path))
    }

    fn check_request_size(&self, data_bytes: usize) -> Result<u16, ClientError> {
        let length = u16::try_from(data_bytes).map_err(|_| ClientError::LimitExceeded {
            what: "request data",
            max: usize::from(u16::MAX),
        })?;
        let size = HEADER_LEN
            .checked_add(data_bytes)
            .ok_or(ClientError::LimitExceeded {
                what: "request",
                max: self.limits.max_request_bytes,
            })?;
        if size > self.limits.max_request_bytes {
            return Err(ClientError::LimitExceeded {
                what: "request",
                max: self.limits.max_request_bytes,
            });
        }
        Ok(length)
    }

    pub async fn version(&mut self) -> Result<String, ClientError> {
        let deadline = self.start_operation()?;
        let reply = self
            .request_until(Command::Version, &[], 0, deadline)
            .await?;
        let version = trim_nul(&reply.data);
        check_deadline(deadline)?;
        Ok(version)
    }

    pub async fn get_file_block(
        &mut self,
        path: &str,
        offset: u32,
    ) -> Result<Vec<u8>, ClientError> {
        let deadline = self.start_operation()?;
        let data = self.path_bytes(path)?;
        let reply = self
            .request_until(Command::GetFile, &data, offset, deadline)
            .await?;
        check_deadline(deadline)?;
        Ok(reply.data)
    }

    pub async fn get_file(&mut self, path: &str) -> Result<Vec<u8>, ClientError> {
        let deadline = self.start_operation()?;
        let data = self.path_bytes(path)?;
        let mut body = Vec::new();
        let mut offset = 0;
        loop {
            check_deadline(deadline)?;
            let block = self
                .request_until(Command::GetFile, &data, offset, deadline)
                .await?
                .data;
            check_deadline(deadline)?;
            if block.is_empty() {
                return Ok(body);
            }
            if block.len() > self.limits.max_file_bytes.saturating_sub(body.len()) {
                return Err(ClientError::LimitExceeded {
                    what: "file bytes",
                    max: self.limits.max_file_bytes,
                });
            }
            let next = advance_offset(offset, block.len())?;
            let short = block.len() < MAX_PAYLOAD;
            body.extend_from_slice(&block);
            check_deadline(deadline)?;
            if short {
                return Ok(body);
            }
            offset = next;
        }
    }

    pub async fn list(&mut self, path: &str) -> Result<Vec<DirEntry>, ClientError> {
        let deadline = self.start_operation()?;
        let data = self.path_bytes(path)?;
        let mut entries = Vec::new();
        let mut received = 0usize;
        let mut offset = 0;
        loop {
            check_deadline(deadline)?;
            let reply = self
                .request_until(Command::GetDir, &data, offset, deadline)
                .await?;
            check_deadline(deadline)?;
            if reply.data.is_empty() {
                return Ok(entries);
            }
            if reply.data.len() > self.limits.max_directory_bytes.saturating_sub(received) {
                return Err(ClientError::LimitExceeded {
                    what: "directory bytes",
                    max: self.limits.max_directory_bytes,
                });
            }
            let next = advance_offset(offset, reply.data.len())?;
            let block = parse_directory_bounded(
                &reply.data,
                self.limits
                    .max_directory_entries
                    .saturating_sub(entries.len()),
            )
            .map_err(|_| ClientError::LimitExceeded {
                what: "directory entries",
                max: self.limits.max_directory_entries,
            })?;
            received += reply.data.len();
            entries.extend(block.entries);
            check_deadline(deadline)?;
            if block.finished {
                return Ok(entries);
            }
            offset = next;
        }
    }

    pub async fn bye(mut self) -> Result<(), ClientError> {
        let deadline = self.start_operation()?;
        self.request_until(Command::Bye, &[], 0, deadline).await?;
        check_deadline(deadline)
    }
}

fn validate_operation_timeout(timeout: Duration) -> Result<(), ClientError> {
    if std::time::Instant::now().checked_add(timeout).is_none() {
        return Err(ClientError::Protocol(
            "operation timeout overflows the clock".into(),
        ));
    }
    Ok(())
}

fn operation_deadline(timeout: Duration) -> Result<tokio::time::Instant, ClientError> {
    validate_operation_timeout(timeout)?;
    if timeout.is_zero() {
        return Err(ClientError::OperationTimedOut);
    }
    tokio::time::Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| ClientError::Protocol("operation timeout overflows the clock".into()))
}

fn check_deadline(deadline: tokio::time::Instant) -> Result<(), ClientError> {
    if tokio::time::Instant::now() >= deadline {
        Err(ClientError::OperationTimedOut)
    } else {
        Ok(())
    }
}

fn advance_offset(offset: u32, bytes: usize) -> Result<u32, ClientError> {
    let bytes = u32::try_from(bytes).map_err(|_| ClientError::OffsetOverflow)?;
    offset.checked_add(bytes).ok_or(ClientError::OffsetOverflow)
}

fn nul_terminated(path: &str) -> Vec<u8> {
    let mut out = path.as_bytes().to_vec();
    out.push(0);
    out
}

fn trim_nul(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.trim_end_matches('\0').to_string()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod limit_tests;

#[cfg(test)]
mod operation_tests;
