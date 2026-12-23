#![cfg(feature = "transport")]

use std::sync::Arc;

use errand::{Error, FetchOptions, InMemoryTofu, TofuStore, Url, fetch_url_with_trust};
use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::PrivatePkcs8KeyDer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const OLD_PIN: [u8; 32] = [7; 32];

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
            vec![cert.der().clone()],
            PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )
        .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

async fn server(reply: &'static [u8]) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let acceptor = acceptor();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            if let Ok(mut tls) = acceptor.accept(tcp).await {
                let _ = tls.read(&mut [0u8; 1024]).await;
                let _ = tls.write_all(reply).await;
                let _ = tls.shutdown().await;
            }
        }
    });
    port
}

/// No store is installed in this process, so every success and refusal here
/// comes from the store the call brought.
#[tokio::test]
async fn each_pinning_scheme_uses_the_store_it_was_given() {
    for (scheme, reply) in [
        ("gemini", &b"20 text/gemini\r\nhi\n"[..]),
        ("titan", &b"20 text/gemini\r\nhi\n"[..]),
        ("scroll", &b"20 text/scroll\r\nAuthor\r\n\r\n\r\nhi\n"[..]),
    ] {
        let port = server(reply).await;
        let target = format!("localhost:{port}");
        let url = Url::parse(&format!("{scheme}://{target}/")).unwrap();
        let options = FetchOptions::default();

        let fresh = Arc::new(InMemoryTofu::new());
        let first = fetch_url_with_trust(&url, None, &options, fresh.clone()).await;
        assert!(first.is_ok(), "{scheme} first contact: {first:?}");
        assert!(fresh.fingerprint(&target).is_some(), "{scheme} pins");

        let stale = Arc::new(InMemoryTofu::new());
        stale.pin(&target, OLD_PIN);
        let changed = fetch_url_with_trust(&url, None, &options, stale.clone()).await;
        assert!(
            matches!(changed, Err(Error::CertificateChanged { .. })),
            "{scheme} refuses a changed certificate: {changed:?}"
        );
        assert_eq!(stale.fingerprint(&target), Some(OLD_PIN));

        let uninstalled = errand::fetch_url(&url).await;
        assert!(
            matches!(&uninstalled, Err(Error::Connect(m)) if m.contains("set_trust_store")),
            "{scheme} installs nothing for the process: {uninstalled:?}"
        );
    }
}
