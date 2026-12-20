use crate::ExposeSecret;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

use rustls::DigitallySignedStruct;
use rustls::SignatureScheme;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use super::helpers::sha256_hex;
use super::status::parse_response_line;
use super::{
    MAX_REQUEST_BYTES, MISFIN_PORT, MisfinAddress, MisfinIdentityMaterial, MisfinStatus,
    normalize_fingerprint,
};

#[cfg(any(feature = "aws-lc", feature = "ring"))]
pub(crate) fn tls_provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[cfg(feature = "aws-lc")]
    return Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    #[cfg(all(feature = "ring", not(feature = "aws-lc")))]
    return Arc::new(rustls::crypto::ring::default_provider());
}

#[cfg(not(any(feature = "aws-lc", feature = "ring")))]
compile_error!(
    "misfin's `client`/`server` features need a TLS provider: enable the `aws-lc` or `ring` feature"
);

#[derive(Debug, Clone, Default)]
pub struct SendOptions {
    pub identity: Option<MisfinIdentityMaterial>,
    pub extra_chain_der: Vec<Vec<u8>>,
    pub port: Option<u16>,
    pub expected_fingerprint: Option<String>,
    pub timeout: Option<Duration>,
    pub send_timeout: Option<Duration>,
    pub connect_addr: Option<std::net::SocketAddr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendReceipt {
    pub status: MisfinStatus,
    pub meta: String,
    pub server_fingerprint: String,
}

#[derive(Debug)]
pub enum SendError {
    WholeSendTimeout { receipt: Option<SendReceipt> },
    InvalidTimeout(&'static str),
    MessageTooLong { request_bytes: usize, max: usize },
    MessageContainsCarriageReturn,
    InvalidHost(String),
    FingerprintMismatch { expected: String, found: String },
    Tls(String),
    Io(String),
    Timeout(&'static str),
    BadResponse(String),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WholeSendTimeout {
                receipt: Some(receipt),
            } => write!(
                formatter,
                "misfin send timed out after server replied {}; acknowledgement retained",
                receipt.status
            ),
            Self::WholeSendTimeout { receipt: None } => write!(
                formatter,
                "misfin send timed out; delivery may be unknown; do not automatically resend"
            ),
            Self::InvalidTimeout(scope) => write!(formatter, "invalid misfin {scope} timeout"),
            Self::MessageTooLong { request_bytes, max } => write!(
                formatter,
                "misfin request would be {request_bytes} bytes (max {max}); split the message"
            ),
            Self::MessageContainsCarriageReturn => {
                write!(
                    formatter,
                    "misfin messages must not contain carriage returns"
                )
            }
            Self::InvalidHost(host) => write!(formatter, "invalid misfin host '{host}'"),
            Self::FingerprintMismatch { expected, found } => write!(
                formatter,
                "misfin server fingerprint mismatch: expected {expected}, found {found}"
            ),
            Self::Tls(message) => write!(formatter, "misfin TLS error: {message}"),
            Self::Io(message) => write!(formatter, "misfin IO error: {message}"),
            Self::Timeout(step) => write!(formatter, "misfin {step} timed out"),
            Self::BadResponse(message) => {
                write!(formatter, "misfin response did not parse: {message}")
            }
        }
    }
}

impl std::error::Error for SendError {}

pub fn build_request(recipient: &MisfinAddress, message: &str) -> Result<String, SendError> {
    if message.contains('\r') {
        return Err(SendError::MessageContainsCarriageReturn);
    }
    let request_bytes = [
        9,
        recipient.mailbox.len(),
        1,
        recipient.host.len(),
        1,
        message.len(),
        2,
    ]
    .into_iter()
    .fold(0usize, usize::saturating_add);
    if request_bytes > MAX_REQUEST_BYTES {
        return Err(SendError::MessageTooLong {
            request_bytes,
            max: MAX_REQUEST_BYTES,
        });
    }
    Ok(format!(
        "misfin://{} {message}\r\n",
        recipient.as_addr_spec()
    ))
}

pub const DEFAULT_STEP_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_SEND_TIMEOUT: Duration = Duration::from_secs(120);

fn validate_timeouts(step: Duration, whole: Duration) -> Result<(), SendError> {
    for (scope, duration) in [("per-step", step), ("whole-send", whole)] {
        if std::time::Instant::now().checked_add(duration).is_none() {
            return Err(SendError::InvalidTimeout(scope));
        }
    }
    if whole.is_zero() {
        return Err(SendError::WholeSendTimeout { receipt: None });
    }
    if step.is_zero() {
        return Err(SendError::Timeout("connect"));
    }
    Ok(())
}

struct SendBudget {
    deadline: Instant,
    step_timeout: Duration,
}

impl SendBudget {
    fn new(step: Duration, whole: Duration) -> Result<Self, SendError> {
        validate_timeouts(step, whole)?;
        Ok(Self {
            deadline: Instant::now()
                .checked_add(whole)
                .ok_or(SendError::InvalidTimeout("whole-send"))?,
            step_timeout: step,
        })
    }

    fn check(&self) -> Result<(), SendError> {
        if Instant::now() >= self.deadline {
            Err(SendError::WholeSendTimeout { receipt: None })
        } else {
            Ok(())
        }
    }

    async fn step<T>(
        &self,
        name: &'static str,
        operation: impl std::future::Future<Output = Result<T, SendError>>,
    ) -> Result<T, SendError> {
        self.check()?;
        let deadline = Instant::now()
            .checked_add(self.step_timeout)
            .unwrap_or(self.deadline)
            .min(self.deadline);
        let result = tokio::time::timeout_at(deadline, operation).await;
        self.check()?;
        if Instant::now() >= deadline {
            return Err(SendError::Timeout(name));
        }
        result.map_err(|_| SendError::Timeout(name))?
    }
}

pub async fn send(
    recipient: &MisfinAddress,
    message: &str,
    options: &SendOptions,
) -> Result<SendReceipt, SendError> {
    let request = build_request(recipient, message)?;
    let server_name = ServerName::try_from(recipient.host.clone())
        .map_err(|_| SendError::InvalidHost(recipient.host.clone()))?;
    let timeout = options.timeout.unwrap_or(DEFAULT_STEP_TIMEOUT);
    let send_timeout = options.send_timeout.unwrap_or(DEFAULT_SEND_TIMEOUT);
    validate_timeouts(timeout, send_timeout)?;

    let provider = tls_provider();
    let algorithms = provider.signature_verification_algorithms;
    let builder = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| SendError::Tls(error.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnySelfSigned { algorithms }));
    let config = match &options.identity {
        Some(identity) => {
            let mut chain = vec![CertificateDer::from(identity.certificate_der.clone())];
            chain.extend(
                options
                    .extra_chain_der
                    .iter()
                    .cloned()
                    .map(CertificateDer::from),
            );
            builder
                .with_client_auth_cert(
                    chain,
                    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
                        identity.private_key_pkcs8_der.expose_secret().to_vec(),
                    )),
                )
                .map_err(|error| SendError::Tls(error.to_string()))?
        }
        None => builder.with_no_client_auth(),
    };
    let connector = TlsConnector::from(Arc::new(config));
    let budget = SendBudget::new(timeout, send_timeout)?;

    let port = options.port.unwrap_or(MISFIN_PORT);
    let connect = async {
        match options.connect_addr {
            Some(addr) => TcpStream::connect(addr).await,
            None => TcpStream::connect((recipient.host.as_str(), port)).await,
        }
    };
    let tcp = budget
        .step("connect", async {
            connect
                .await
                .map_err(|error| SendError::Io(error.to_string()))
        })
        .await?;
    let mut tls = budget
        .step("TLS handshake", async {
            connector
                .connect(server_name, tcp)
                .await
                .map_err(|error| SendError::Tls(error.to_string()))
        })
        .await?;

    let server_fingerprint = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|certs| certs.first())
        .map(|cert| sha256_hex(cert.as_ref()))
        .ok_or_else(|| SendError::Tls("server presented no certificate".to_string()))?;

    if let Some(expected) = &options.expected_fingerprint
        && normalize_fingerprint(expected) != server_fingerprint
    {
        return Err(close_after_refusal(
            &mut tls,
            &budget,
            SendError::FingerprintMismatch {
                expected: normalize_fingerprint(expected),
                found: server_fingerprint,
            },
        )
        .await);
    }

    budget
        .step("request write", async {
            tls.write_all(request.as_bytes())
                .await
                .map_err(|error| SendError::Io(error.to_string()))
        })
        .await?;
    finish_response(&mut tls, &budget, server_fingerprint).await
}

async fn close_after_refusal<S>(
    stream: &mut S,
    budget: &SendBudget,
    refusal: SendError,
) -> SendError
where
    S: tokio::io::AsyncWrite + Unpin,
{
    let _ = budget
        .step("TLS close", async {
            stream
                .shutdown()
                .await
                .map_err(|error| SendError::Io(error.to_string()))
        })
        .await;
    refusal
}

async fn finish_response<S>(
    stream: &mut S,
    budget: &SendBudget,
    server_fingerprint: String,
) -> Result<SendReceipt, SendError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let line = budget
        .step("response read", read_response_line(stream))
        .await?;
    let (status, meta) = parse_response_line(&line).map_err(SendError::BadResponse)?;
    let receipt = SendReceipt {
        status,
        meta,
        server_fingerprint,
    };
    let _ = budget
        .step("TLS close", async {
            stream
                .shutdown()
                .await
                .map_err(|error| SendError::Io(error.to_string()))
        })
        .await;
    if budget.check().is_err() {
        Err(SendError::WholeSendTimeout {
            receipt: Some(receipt),
        })
    } else {
        Ok(receipt)
    }
}

async fn read_response_line<S>(stream: &mut S) -> Result<String, SendError>
where
    S: tokio::io::AsyncRead + Unpin,
{
    let mut buf = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    loop {
        let count = stream
            .read(&mut byte)
            .await
            .map_err(|error| SendError::Io(error.to_string()))?;
        if count == 0 {
            return Err(SendError::BadResponse("response ended without CRLF".into()));
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n") {
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        if byte[0] == b'\n' || buf.len() >= MAX_REQUEST_BYTES {
            return Err(SendError::BadResponse(
                "response has no CRLF within its byte limit".into(),
            ));
        }
    }
}

#[cfg(test)]
#[path = "client_deadline_tests.rs"]
mod client_deadline_tests;

#[cfg(test)]
#[path = "client_signature_tests.rs"]
mod client_signature_tests;

#[derive(Debug)]
struct AcceptAnySelfSigned {
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for AcceptAnySelfSigned {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(spec: &str) -> MisfinAddress {
        MisfinAddress::parse(spec).unwrap()
    }

    #[test]
    fn requests_carry_scheme_recipient_and_crlf() {
        let request = build_request(&addr("mark@example.test"), "Hello there").unwrap();
        assert_eq!(request, "misfin://mark@example.test Hello there\r\n");
    }

    #[test]
    fn newlines_are_allowed_but_carriage_returns_are_not() {
        assert!(build_request(&addr("a@b.test"), "line one\nline two").is_ok());
        assert!(matches!(
            build_request(&addr("a@b.test"), "bad\r\nline"),
            Err(SendError::MessageContainsCarriageReturn)
        ));
    }

    #[test]
    fn oversize_requests_are_rejected_with_the_spec_ceiling() {
        let long_message = "x".repeat(MAX_REQUEST_BYTES);
        match build_request(&addr("a@b.test"), &long_message) {
            Err(SendError::MessageTooLong { max, .. }) => assert_eq!(max, MAX_REQUEST_BYTES),
            other => panic!("expected MessageTooLong, got {other:?}"),
        }
    }
}
