#![cfg(feature = "gemini")]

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
        #[cfg(feature = "transport")]
        ("titan", &b"20 text/gemini\r\nhi\n"[..]),
        #[cfg(feature = "transport")]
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

#[tokio::test]
async fn gemini_preserves_meta_bytes_and_challenges_under_the_call_budget() {
    use errand::Status;
    let options = FetchOptions {
        max_body_bytes: 4,
        ..FetchOptions::default()
    };
    for (reply, code, status, meta) in [
        (
            &b"20 text/gemini\r\nab\x00\xff"[..],
            20,
            Status::Success,
            "text/gemini",
        ),
        (
            &b"20 text/markdown; charset=utf-8\r\nab\x00\xff"[..],
            20,
            Status::Success,
            "text/markdown; charset=utf-8",
        ),
        (
            &b"30 https://example.invalid/\r\n"[..],
            30,
            Status::Redirect,
            "https://example.invalid/",
        ),
        (&b"11 password\r\n"[..], 11, Status::Input, "password"),
        (
            &b"60 certificate\r\n"[..],
            60,
            Status::CertRequired,
            "certificate",
        ),
    ] {
        let port = server(reply).await;
        let url = Url::parse(&format!("gemini://127.0.0.1:{port}/")).unwrap();
        let pins = Arc::new(InMemoryTofu::new());
        let page = fetch_url_with_trust(&url, None, &options, pins.clone())
            .await
            .unwrap();
        assert_eq!(page.raw_status, Some(code));
        assert_eq!(page.status, status);
        assert_eq!(page.meta, meta);
        if status == Status::Success {
            assert_eq!(page.body, b"ab\x00\xff");
            let smaller = FetchOptions {
                max_body_bytes: 3,
                ..options
            };
            assert!(matches!(
                fetch_url_with_trust(&url, None, &smaller, pins).await,
                Err(Error::Protocol(_))
            ));
        } else {
            assert!(page.body.is_empty());
        }
    }
}

#[tokio::test]
async fn stalled_gemini_body_obeys_the_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("gemini://{}/", listener.local_addr().unwrap())).unwrap();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut tls = acceptor().accept(tcp).await.unwrap();
        let _ = tls.read(&mut [0; 1024]).await.unwrap();
        tls.write_all(b"20 text/gemini\r\n#").await.unwrap();
        tls.flush().await.unwrap();
        let _ = tls.read(&mut [0; 1]).await;
    });
    let options = FetchOptions {
        timeout: std::time::Duration::from_millis(500),
        ..FetchOptions::default()
    };
    let result = fetch_url_with_trust(&url, None, &options, Arc::new(InMemoryTofu::new())).await;
    assert!(matches!(result, Err(Error::Timeout)));
    server.await.unwrap();
}

#[tokio::test]
async fn unsupported_schemes_cannot_reach_a_listener() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    for scheme in [
        "http",
        "https",
        #[cfg(not(feature = "transport"))]
        "gopher",
        #[cfg(not(feature = "transport"))]
        "titan",
    ] {
        let url = format!("{scheme}://{}/", listener.local_addr().unwrap());
        assert_eq!(errand::Scheme::parse(scheme), None);
        assert!(
            matches!(errand::fetch(&url).await, Err(Error::UnsupportedScheme(s)) if s == scheme)
        );
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
