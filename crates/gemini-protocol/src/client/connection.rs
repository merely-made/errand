use std::sync::Arc;

use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use url::Url;

use super::{
    ClientError, ClientIdentity, DEFAULT_PORT, FetchOptions, MAX_REQUEST, Response, ResponseHead,
    exchange_streaming_with_options,
};
use crate::TofuStore;

#[cfg(feature = "tls")]
pub async fn fetch(url: &str) -> Result<Response, ClientError> {
    let url = Url::parse(url).map_err(|e| ClientError::BadUrl(e.to_string()))?;
    fetch_url(&url).await
}

#[cfg(feature = "tls")]
pub async fn fetch_url(url: &Url) -> Result<Response, ClientError> {
    fetch_url_inner(url, None).await
}

#[cfg(feature = "tls")]
pub async fn fetch_url_streaming<F>(url: &Url, on_chunk: F) -> Result<Response, ClientError>
where
    F: FnMut(&ResponseHead, &[u8]),
{
    fetch_url_streaming_inner(url, None, on_chunk).await
}

#[cfg(feature = "tls")]
pub async fn fetch_url_with_identity(
    url: &Url,
    identity: ClientIdentity<'_>,
) -> Result<Response, ClientError> {
    fetch_url_inner(url, Some(identity)).await
}

#[cfg(feature = "tls")]
pub async fn fetch_url_streaming_with_identity<F>(
    url: &Url,
    identity: ClientIdentity<'_>,
    on_chunk: F,
) -> Result<Response, ClientError>
where
    F: FnMut(&ResponseHead, &[u8]),
{
    fetch_url_streaming_inner(url, Some(identity), on_chunk).await
}

#[cfg(feature = "tls")]
async fn fetch_url_inner(
    url: &Url,
    identity: Option<ClientIdentity<'_>>,
) -> Result<Response, ClientError> {
    fetch_url_streaming_inner(url, identity, |_, _| {}).await
}

#[cfg(feature = "tls")]
async fn fetch_url_streaming_inner<F>(
    url: &Url,
    identity: Option<ClientIdentity<'_>>,
    on_chunk: F,
) -> Result<Response, ClientError>
where
    F: FnMut(&ResponseHead, &[u8]),
{
    fetch_url_streaming_with_options(url, identity, &FetchOptions::default(), on_chunk).await
}

#[cfg(feature = "tls")]
pub async fn fetch_url_with_options(
    url: &Url,
    identity: Option<ClientIdentity<'_>>,
    options: &FetchOptions,
) -> Result<Response, ClientError> {
    fetch_url_streaming_with_options(url, identity, options, |_, _| {}).await
}

#[cfg(feature = "tls")]
pub async fn fetch_url_streaming_with_options<F>(
    url: &Url,
    identity: Option<ClientIdentity<'_>>,
    options: &FetchOptions,
    on_chunk: F,
) -> Result<Response, ClientError>
where
    F: FnMut(&ResponseHead, &[u8]),
{
    fetch_url_streaming_with_trust(url, identity, options, None, on_chunk).await
}

/// Fetches against `trust` instead of the store `set_trust_store` installed.
/// `None` uses the installed one.
#[cfg(feature = "tls")]
pub async fn fetch_url_streaming_with_trust<F>(
    url: &Url,
    identity: Option<ClientIdentity<'_>>,
    options: &FetchOptions,
    trust: Option<Arc<dyn TofuStore>>,
    on_chunk: F,
) -> Result<Response, ClientError>
where
    F: FnMut(&ResponseHead, &[u8]),
{
    tokio::time::timeout(options.timeout, async {
        let (host, port) = request_target(url, options)?;
        let mut stream = tofu_connect_inner(host, port, identity, trust).await?;
        exchange_streaming_with_options(url, &mut stream, options, on_chunk).await
    })
    .await
    .map_err(|_| ClientError::Timeout)?
}

#[cfg(feature = "tls")]
pub async fn fetch_url_over(
    url: &Url,
    tcp: TcpStream,
    options: &FetchOptions,
) -> Result<Response, ClientError> {
    tokio::time::timeout(options.timeout, async {
        let (host, port) = request_target(url, options)?;
        let mut stream = tofu_handshake(host, port, tcp, None, required_store(None)?).await?;
        exchange_streaming_with_options(url, &mut stream, options, |_, _| {}).await
    })
    .await
    .map_err(|_| ClientError::Timeout)?
}

#[cfg(feature = "tls")]
fn request_target<'a>(url: &'a Url, options: &FetchOptions) -> Result<(&'a str, u16), ClientError> {
    let max = options.max_request_bytes.min(MAX_REQUEST);
    if url.as_str().len().saturating_add(2) > max {
        return Err(ClientError::Protocol(format!(
            "request exceeds {max} bytes"
        )));
    }
    let host = url
        .host_str()
        .ok_or_else(|| ClientError::BadUrl("gemini URL has no host".into()))?;
    Ok((host, url.port().unwrap_or(DEFAULT_PORT)))
}

#[cfg(feature = "tls")]
pub async fn tofu_connect(
    host: &str,
    port: u16,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ClientError> {
    tofu_connect_inner(host, port, None, None).await
}

/// `tofu_connect` against `trust` instead of the installed store. `None` uses
/// the installed one.
#[cfg(feature = "tls")]
pub async fn tofu_connect_with_trust(
    host: &str,
    port: u16,
    trust: Option<Arc<dyn TofuStore>>,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ClientError> {
    tofu_connect_inner(host, port, None, trust).await
}

#[cfg(feature = "tls")]
pub(crate) async fn tofu_connect_inner(
    host: &str,
    port: u16,
    identity: Option<ClientIdentity<'_>>,
    trust: Option<Arc<dyn TofuStore>>,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ClientError> {
    let store = required_store(trust)?;
    let tcp = TcpStream::connect((host, port))
        .await
        .map_err(|e| ClientError::Connect(format!("tcp {host}:{port}: {e}")))?;
    tofu_handshake(host, port, tcp, identity, store).await
}

#[cfg(feature = "tls")]
fn required_store(trust: Option<Arc<dyn TofuStore>>) -> Result<Arc<dyn TofuStore>, ClientError> {
    use crate::tofu;

    trust
        .or_else(tofu::trust_store)
        .ok_or_else(|| ClientError::Connect(tofu::NO_TRUST_STORE.into()))
}

#[cfg(feature = "tls")]
async fn tofu_handshake(
    host: &str,
    port: u16,
    tcp: TcpStream,
    identity: Option<ClientIdentity<'_>>,
    store: Arc<dyn TofuStore>,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ClientError> {
    use crate::{tls, tofu};

    let target = tofu::target(host, port);
    let pinned = store.fingerprint(&target);
    let (connector, seen) =
        tls::pinning_connector(pinned, identity).map_err(ClientError::Connect)?;

    let server_name = ServerName::try_from(host.to_string())
        .map_err(|e| ClientError::Connect(format!("server name {host}: {e}")))?;
    let stream = match connector.connect(server_name, tcp).await {
        Ok(tls) => tls,
        Err(e) => {
            if let (Some(pinned), Some(seen)) = (pinned, *seen.lock().unwrap())
                && pinned != seen
            {
                return Err(ClientError::CertificateChanged {
                    host: target,
                    pinned: tofu::hex(&pinned),
                    seen: tofu::hex(&seen),
                });
            }
            return Err(ClientError::Connect(format!("tls handshake: {e}")));
        }
    };

    if pinned.is_none()
        && let Some(fingerprint) = *seen.lock().unwrap()
    {
        store
            .try_pin(&target, fingerprint)
            .map_err(|error| ClientError::Io(format!("trust store: {error}")))?;
    }

    Ok(stream)
}
