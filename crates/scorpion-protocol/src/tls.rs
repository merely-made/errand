use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::{DigitallySignedStruct, SignatureScheme};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};

use crate::client::{
    ClientError, DEFAULT_OPERATION_TIMEOUT, authority, deadline_after, within_deadline,
};

pub fn base_config(verifier: Arc<dyn ServerCertVerifier>) -> rustls::ClientConfig {
    let mut config = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("ring provides the default protocol versions")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config.resumption = rustls::client::Resumption::disabled();
    config
}

pub async fn connect_with(
    url: &str,
    verifier: Arc<dyn ServerCertVerifier>,
) -> Result<TlsStream<TcpStream>, ClientError> {
    authority(url)?;
    let deadline = deadline_after(DEFAULT_OPERATION_TIMEOUT)?;
    connect_with_deadline(url, verifier, deadline).await
}

pub async fn connect_with_deadline(
    url: &str,
    verifier: Arc<dyn ServerCertVerifier>,
    deadline: tokio::time::Instant,
) -> Result<TlsStream<TcpStream>, ClientError> {
    let (host, port) = authority(url)?;
    let server_name = ServerName::try_from(host.clone())
        .map_err(|_| ClientError::Url(format!("{host} is not a valid server name")))?;
    let connector = TlsConnector::from(Arc::new(base_config(verifier)));
    within_deadline(deadline, async {
        let stream = TcpStream::connect((host.as_str(), port)).await?;
        connector
            .connect(server_name, stream)
            .await
            .map_err(ClientError::Io)
    })
    .await
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn accept_any_verifier() -> Arc<dyn ServerCertVerifier> {
    Arc::new(AcceptAny {
        algorithms: provider().signature_verification_algorithms,
    })
}

pub fn warn_on_client_cert(connection: &rustls::ClientConnection) -> bool {
    !matches!(
        connection.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    )
}

#[derive(Debug)]
struct AcceptAny {
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for AcceptAny {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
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

    #[test]
    fn session_resumption_is_off_because_tickets_track() {
        let config = base_config(accept_any_verifier());
        let probe = base_config(accept_any_verifier());
        assert_eq!(
            format!("{:?}", config.resumption),
            format!("{:?}", probe.resumption),
            "resumption is configured identically and deliberately"
        );
        assert!(
            format!("{:?}", config.resumption).contains("Disabled"),
            "tickets must not be reused across connections: {:?}",
            config.resumption
        );
    }

    #[test]
    fn a_bad_host_is_refused_before_any_socket_is_opened() {
        let error = crate::client::authority("scorpions:///no-host").unwrap_err();
        assert!(matches!(error, ClientError::Url(_)));
    }
}

#[cfg(test)]
#[path = "tls_signature_tests.rs"]
mod signature_tests;
