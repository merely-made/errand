#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]

pub const DEFAULT_PORT: u16 = 1961;
pub const DEFAULT_TLS_PORT: u16 = 1965;
pub const NOISE_PORT: u16 = 1968;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Redirect,
    Nok,
}

impl Status {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "20" => Some(Self::Ok),
            "30" => Some(Self::Redirect),
            "40" => Some(Self::Nok),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub status: Status,
    pub meta: String,
}

pub fn parse_header(line: &str) -> Option<Header> {
    let line = line.trim_end_matches(['\r', '\n']);
    let (code, meta) = match line.split_once(' ') {
        Some((code, meta)) => (code, meta),
        None => (line, ""),
    };
    Some(Header {
        status: Status::from_code(code)?,
        meta: meta.trim().to_string(),
    })
}

pub fn request_line(iri: &str) -> String {
    format!("{iri}\r\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Text(String),
    Link(LinkLine),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkLine {
    pub url: String,
    pub attributes: Vec<(String, String)>,
    pub label: Option<String>,
}

pub fn parse_body(body: &str) -> Vec<Line> {
    body.lines()
        .map(|line| match line.strip_prefix("=>") {
            Some(rest) => Line::Link(parse_link(rest)),
            None => Line::Text(line.to_string()),
        })
        .collect()
}

fn parse_link(rest: &str) -> LinkLine {
    let mut tokens = rest.split_whitespace();
    let url = tokens.next().unwrap_or("").to_string();
    let mut attributes = Vec::new();
    let mut label_parts = Vec::new();
    for token in tokens {
        match token.split_once('=') {
            Some((key, value)) if label_parts.is_empty() && !key.is_empty() => {
                attributes.push((key.to_string(), value.to_string()));
            }
            _ => label_parts.push(token),
        }
    }
    LinkLine {
        url,
        attributes,
        label: (!label_parts.is_empty()).then(|| label_parts.join(" ")),
    }
}

#[cfg(feature = "client")]
mod client;

#[cfg(feature = "client")]
pub use client::{
    ClientError, Limits, Options, Response, exchange, exchange_with_limits, exchange_with_options,
    fetch, fetch_with_limits, fetch_with_options,
};

#[cfg(feature = "tls")]
pub async fn fetch_tls(iri: &str) -> Result<Response, ClientError> {
    fetch_tls_with_limits(iri, &Limits::default()).await
}

#[cfg(feature = "tls")]
pub async fn fetch_tls_with_limits(iri: &str, limits: &Limits) -> Result<Response, ClientError> {
    fetch_tls_with_options(
        iri,
        &Options {
            limits: *limits,
            ..Options::default()
        },
    )
    .await
}

#[cfg(feature = "tls")]
pub async fn fetch_tls_with_options(iri: &str, options: &Options) -> Result<Response, ClientError> {
    let limits = &options.limits;
    client::check_request(iri, limits)?;
    let parsed = url::Url::parse(iri).map_err(|e| ClientError::BadUrl(e.to_string()))?;
    if parsed.scheme() != "text" {
        return Err(ClientError::BadUrl(format!(
            "scheme {} is not text",
            parsed.scheme()
        )));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| ClientError::BadUrl("text IRI has no host".into()))?
        .to_string();
    let port = parsed.port().unwrap_or(DEFAULT_TLS_PORT);
    let deadline = client::operation_deadline(options.operation_timeout)?;
    let result = tokio::time::timeout_at(deadline, async {
        let mut stream = tls::connect(&host, port, deadline).await?;
        client::exchange_inner(iri, &mut stream, limits, deadline).await
    })
    .await
    .map_err(|_| ClientError::TimedOut)?;
    client::check_deadline(deadline)?;
    result
}

#[cfg(feature = "tls")]
mod tls {
    use std::sync::Arc;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::WebPkiSupportedAlgorithms;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};
    use tokio::net::TcpStream;
    use tokio_rustls::TlsConnector;

    use super::ClientError;

    pub(crate) async fn connect(
        host: &str,
        port: u16,
        deadline: tokio::time::Instant,
    ) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ClientError> {
        super::client::check_deadline(deadline)?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let algorithms = provider.signature_verification_algorithms;
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| ClientError::Connect(e.to_string()))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAny { algorithms }))
            .with_no_client_auth();
        super::client::check_deadline(deadline)?;
        let tcp = TcpStream::connect((host, port))
            .await
            .map_err(|e| ClientError::Connect(format!("tcp {host}:{port}: {e}")))?;
        let name = ServerName::try_from(host.to_string())
            .map_err(|e| ClientError::Connect(format!("server name {host}: {e}")))?;
        super::client::check_deadline(deadline)?;
        TlsConnector::from(Arc::new(config))
            .connect(name, tcp)
            .await
            .map_err(|e| ClientError::Connect(format!("tls handshake: {e}")))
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_statuses_parse_and_a_fourth_does_not() {
        assert_eq!(
            parse_header("20 text/plain;charset=utf-8"),
            Some(Header {
                status: Status::Ok,
                meta: "text/plain;charset=utf-8".into()
            })
        );
        assert_eq!(
            parse_header("30 text://textprotocol.org/").unwrap().status,
            Status::Redirect
        );
        assert_eq!(parse_header("40 NOK").unwrap().status, Status::Nok);
        assert_eq!(
            parse_header("51 not found"),
            None,
            "the protocol has three codes"
        );
        assert_eq!(parse_header("garbage"), None);
    }

    #[test]
    fn the_request_is_an_iri_and_a_crlf_and_nothing_else() {
        assert_eq!(
            request_line("text://textprotocol.org/"),
            "text://textprotocol.org/\r\n"
        );
    }

    #[test]
    fn the_specs_own_link_example_parses() {
        let lines = parse_body("=> text://textprotocol.org/license.txt rel=license CC0-1.0\n");
        let Line::Link(link) = &lines[0] else {
            panic!("expected a link");
        };
        assert_eq!(link.url, "text://textprotocol.org/license.txt");
        assert_eq!(
            link.attributes,
            vec![("rel".to_string(), "license".to_string())]
        );
        assert_eq!(link.label.as_deref(), Some("CC0-1.0"));
    }

    #[test]
    fn a_bare_link_has_no_attributes_and_no_label() {
        let Line::Link(link) = &parse_body("=> text://example.org/\n")[0] else {
            panic!();
        };
        assert!(link.attributes.is_empty());
        assert_eq!(link.label, None);
    }

    #[test]
    fn an_equals_inside_a_label_stays_label_text() {
        let Line::Link(link) = &parse_body("=> text://x/ rel=next E = mc squared\n")[0] else {
            panic!();
        };
        assert_eq!(link.attributes.len(), 1);
        assert_eq!(link.label.as_deref(), Some("E = mc squared"));
    }

    #[test]
    fn everything_else_is_verbatim_text() {
        let lines = parse_body("# not a heading\n* not a list\nplain\n");
        assert!(lines.iter().all(|l| matches!(l, Line::Text(_))));
    }

    #[cfg(feature = "client")]
    mod client_tests {
        use super::super::*;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        #[tokio::test]
        async fn a_success_reads_its_body_and_a_redirect_does_not() {
            let (mut client, mut server) = tokio::io::duplex(4096);
            tokio::spawn(async move {
                let mut buf = [0u8; 128];
                let n = server.read(&mut buf).await.unwrap();
                assert_eq!(&buf[..n], b"text://example.org/\r\n");
                server
                    .write_all(b"20 text/plain;charset=utf-8\r\nhello\n")
                    .await
                    .unwrap();
                server.shutdown().await.unwrap();
            });
            let response = exchange("text://example.org/", &mut client).await.unwrap();
            assert_eq!(response.header.status, Status::Ok);
            assert_eq!(response.body, b"hello\n");

            let (mut client, mut server) = tokio::io::duplex(4096);
            tokio::spawn(async move {
                let mut buf = [0u8; 128];
                let _ = server.read(&mut buf).await.unwrap();
                server
                    .write_all(b"30 text://example.org/moved\r\nignored")
                    .await
                    .unwrap();
                server.shutdown().await.unwrap();
            });
            let response = exchange("text://example.org/", &mut client).await.unwrap();
            assert_eq!(response.header.status, Status::Redirect);
            assert!(response.body.is_empty(), "a redirect carries no body");
        }

        #[tokio::test]
        async fn another_scheme_is_refused() {
            let error = fetch("gemini://example.org/").await.unwrap_err();
            assert!(matches!(error, ClientError::BadUrl(_)), "got {error:?}");
        }
    }
}

#[cfg(all(test, feature = "client"))]
mod limits_tests;

#[cfg(all(test, feature = "client"))]
mod deadline_tests;

#[cfg(all(test, feature = "tls"))]
mod tls_signature_tests;
