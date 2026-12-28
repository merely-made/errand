#![cfg(feature = "client-tls")]

use std::sync::Arc;

use gemini_protocol::client::{FetchOptions, fetch_url_over};
use gemini_protocol::{InMemoryTofu, set_trust_store};
use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

fn acceptor() -> TlsAcceptor {
    let key = KeyPair::generate().unwrap();
    let cert = CertificateParams::new(vec!["localhost".into()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(cert.der().to_vec())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
        )
        .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

#[tokio::test]
async fn a_dialed_connection_is_used_instead_of_the_url_host() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut tls = acceptor().accept(tcp).await.unwrap();
        let mut request = [0u8; 256];
        let read = tls.read(&mut request).await.unwrap();
        tls.write_all(b"20 text/gemini\r\ndialed\n").await.unwrap();
        tls.shutdown().await.unwrap();
        String::from_utf8_lossy(&request[..read]).into_owned()
    });

    set_trust_store(Arc::new(InMemoryTofu::new()));
    let url = url::Url::parse("gemini://name.invalid/page").unwrap();
    let tcp = TcpStream::connect(address).await.unwrap();
    let response = fetch_url_over(&url, tcp, &FetchOptions::default())
        .await
        .unwrap();
    assert_eq!(response.body, b"dialed\n");
    assert_eq!(server.await.unwrap(), "gemini://name.invalid/page\r\n");
}
