use std::sync::Arc;

#[cfg(feature = "transport")]
mod finger;
mod gemini;
#[cfg(feature = "transport")]
mod gopher;
#[cfg(feature = "transport")]
mod guppy;
#[cfg(feature = "transport")]
mod misfin;
#[cfg(feature = "transport")]
mod nex;
#[cfg(feature = "transport")]
mod scroll;
#[cfg(feature = "transport")]
mod spartan;
#[cfg(feature = "transport")]
mod titan;

#[cfg(feature = "transport")]
pub use ::misfin::SendReceipt as MisfinSendReceipt;
pub use gemini::exchange as gemini_exchange;
pub use gemini_protocol::ClientIdentity as GeminiClientIdentity;
pub use gemini_protocol::{InMemoryTofu, PermissiveTofu, TofuStore, set_trust_store, trust_store};
#[cfg(feature = "transport")]
pub use misfin::{
    ClientIdentity, MISFIN_PORT, SendOptions as MisfinSendOptions, send as misfin_send,
    send_with_options as misfin_send_with_options,
};
#[cfg(feature = "transport")]
pub use scroll::{fetch_with as scroll_fetch, fetch_with_options as scroll_fetch_with_options};
#[cfg(feature = "transport")]
pub use spartan::{submit as spartan_submit, submit_with_options as spartan_submit_with_options};
#[cfg(feature = "transport")]
pub use titan::{
    upload as titan_upload, upload_with_identity as titan_upload_with_identity,
    upload_with_identity_and_options as titan_upload_with_identity_and_options,
    upload_with_options as titan_upload_with_options,
};
pub use url::Url;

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
            max_request_bytes: 4096,
            max_header_line_bytes: 4096,
            max_body_bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Gemini,
    #[cfg(feature = "transport")]
    Gopher,
    #[cfg(feature = "transport")]
    Finger,
    #[cfg(feature = "transport")]
    Spartan,
    #[cfg(feature = "transport")]
    Nex,
    #[cfg(feature = "transport")]
    Guppy,
    #[cfg(feature = "transport")]
    Titan,
    #[cfg(feature = "transport")]
    Scroll,
}

impl Scheme {
    pub fn default_port(self) -> u16 {
        match self {
            Scheme::Gemini => 1965,
            #[cfg(feature = "transport")]
            Scheme::Gopher => 70,
            #[cfg(feature = "transport")]
            Scheme::Finger => 79,
            #[cfg(feature = "transport")]
            Scheme::Spartan => 300,
            #[cfg(feature = "transport")]
            Scheme::Nex => 1900,
            #[cfg(feature = "transport")]
            Scheme::Guppy => 6775,
            #[cfg(feature = "transport")]
            Scheme::Titan => 1965,
            #[cfg(feature = "transport")]
            Scheme::Scroll => 5699,
        }
    }

    pub fn parse(scheme: &str) -> Option<Scheme> {
        match scheme {
            "gemini" => Some(Scheme::Gemini),
            #[cfg(feature = "transport")]
            "gopher" => Some(Scheme::Gopher),
            #[cfg(feature = "transport")]
            "finger" => Some(Scheme::Finger),
            #[cfg(feature = "transport")]
            "spartan" => Some(Scheme::Spartan),
            #[cfg(feature = "transport")]
            "nex" => Some(Scheme::Nex),
            #[cfg(feature = "transport")]
            "guppy" => Some(Scheme::Guppy),
            #[cfg(feature = "transport")]
            "titan" => Some(Scheme::Titan),
            #[cfg(feature = "transport")]
            "scroll" => Some(Scheme::Scroll),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Success,
    Input,
    Redirect,
    Failure,
    CertRequired,
}

#[derive(Clone, Debug)]
pub struct Response {
    pub url: Url,
    pub status: Status,
    pub raw_status: Option<u8>,
    pub meta: String,
    pub body: Vec<u8>,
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

#[derive(Clone, Debug)]
pub enum Error {
    UnsupportedScheme(String),
    BadUrl(String),
    Connect(String),
    Io(String),
    Protocol(String),
    Timeout,
    #[cfg(feature = "transport")]
    MisfinSendTimeout {
        receipt: Option<MisfinSendReceipt>,
    },
    CertificateChanged {
        host: String,
        pinned: String,
        seen: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::UnsupportedScheme(s) => write!(f, "unsupported scheme: {s}"),
            Error::BadUrl(s) => write!(f, "bad URL: {s}"),
            Error::Connect(s) => write!(f, "connect: {s}"),
            Error::Io(s) => write!(f, "io: {s}"),
            Error::Protocol(s) => write!(f, "protocol: {s}"),
            Error::Timeout => write!(f, "fetch timed out"),
            #[cfg(feature = "transport")]
            Error::MisfinSendTimeout { receipt: Some(_) } => {
                write!(f, "misfin send timed out after acknowledgment")
            }
            #[cfg(feature = "transport")]
            Error::MisfinSendTimeout { receipt: None } => {
                write!(f, "misfin send timed out; delivery outcome unknown")
            }
            Error::CertificateChanged { host, pinned, seen } => write!(
                f,
                "certificate for {host} changed (possible MITM); pinned {pinned}, saw {seen}"
            ),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyChunk<'a> {
    pub content_type: Option<&'a str>,
    pub bytes: &'a [u8],
}

pub async fn fetch(url: &str) -> Result<Response, Error> {
    let parsed = Url::parse(url).map_err(|e| Error::BadUrl(e.to_string()))?;
    fetch_url(&parsed).await
}

pub async fn fetch_url(url: &Url) -> Result<Response, Error> {
    fetch_url_with_options(url, &FetchOptions::default()).await
}

pub async fn fetch_url_with_identity(
    url: &Url,
    identity: GeminiClientIdentity<'_>,
) -> Result<Response, Error> {
    if Scheme::parse(url.scheme()) != Some(Scheme::Gemini) {
        return Err(Error::UnsupportedScheme(url.scheme().to_string()));
    }
    fetch_url_with_identity_and_options(url, Some(identity), &FetchOptions::default()).await
}

pub async fn fetch_gemini_url_streaming<F>(url: &Url, on_chunk: F) -> Result<Response, Error>
where
    F: FnMut(BodyChunk<'_>),
{
    fetch_gemini_url_streaming_with_options(url, &FetchOptions::default(), on_chunk).await
}

pub async fn fetch_gemini_url_streaming_with_identity<F>(
    url: &Url,
    identity: GeminiClientIdentity<'_>,
    on_chunk: F,
) -> Result<Response, Error>
where
    F: FnMut(BodyChunk<'_>),
{
    fetch_gemini_url_streaming_with_identity_and_options(
        url,
        Some(identity),
        &FetchOptions::default(),
        on_chunk,
    )
    .await
}

pub async fn fetch_gemini_url_streaming_with_options<F>(
    url: &Url,
    options: &FetchOptions,
    on_chunk: F,
) -> Result<Response, Error>
where
    F: FnMut(BodyChunk<'_>),
{
    fetch_gemini_url_streaming_with_identity_and_options(url, None, options, on_chunk).await
}

pub async fn fetch_gemini_url_streaming_with_identity_and_options<F>(
    url: &Url,
    identity: Option<GeminiClientIdentity<'_>>,
    options: &FetchOptions,
    mut on_chunk: F,
) -> Result<Response, Error>
where
    F: FnMut(BodyChunk<'_>),
{
    if Scheme::parse(url.scheme()) != Some(Scheme::Gemini) {
        return Err(Error::UnsupportedScheme(url.scheme().to_string()));
    }
    let started = std::time::Instant::now();
    let result = gemini::fetch_streaming(url, identity, options, |head, bytes| {
        on_chunk(BodyChunk {
            content_type: head.mime(),
            bytes,
        });
    })
    .await;
    trace_fetch_result(url, started, &result);
    result
}

pub async fn fetch_with_options(url: &str, options: &FetchOptions) -> Result<Response, Error> {
    let parsed = Url::parse(url).map_err(|e| Error::BadUrl(e.to_string()))?;
    fetch_url_with_options(&parsed, options).await
}

pub async fn fetch_url_with_options(url: &Url, options: &FetchOptions) -> Result<Response, Error> {
    fetch_url_with_identity_and_options(url, None, options).await
}

pub async fn fetch_url_with_identity_and_options(
    url: &Url,
    identity: Option<GeminiClientIdentity<'_>>,
    options: &FetchOptions,
) -> Result<Response, Error> {
    fetch_url_with_store(url, identity, options, None).await
}

/// Fetches with `trust` as the pin store for this call. The store
/// `set_trust_store` installed is neither read nor changed.
pub async fn fetch_url_with_trust(
    url: &Url,
    identity: Option<GeminiClientIdentity<'_>>,
    options: &FetchOptions,
    trust: Arc<dyn TofuStore>,
) -> Result<Response, Error> {
    fetch_url_with_store(url, identity, options, Some(trust)).await
}

async fn fetch_url_with_store(
    url: &Url,
    identity: Option<GeminiClientIdentity<'_>>,
    options: &FetchOptions,
    trust: Option<Arc<dyn TofuStore>>,
) -> Result<Response, Error> {
    if identity.is_some() && Scheme::parse(url.scheme()) != Some(Scheme::Gemini) {
        return Err(Error::UnsupportedScheme(url.scheme().to_string()));
    }
    let started = std::time::Instant::now();
    let result = tokio::time::timeout(
        options.timeout,
        fetch_url_inner(url, identity, options, trust),
    )
    .await
    .map_err(|_| Error::Timeout)
    .and_then(|result| result);
    trace_fetch_result(url, started, &result);
    result
}

fn trace_fetch_result(url: &Url, started: std::time::Instant, result: &Result<Response, Error>) {
    let elapsed_ms = started.elapsed().as_millis();
    let scheme = url.scheme();
    let trace_url = trace_url(url);
    match &result {
        Ok(response) => {
            tracing::debug!(
                target: "errand",
                url = %trace_url,
                scheme,
                status = ?response.status,
                raw_status = ?response.raw_status,
                byte_len = response.body.len(),
                elapsed_ms,
                "smolweb fetch complete"
            );
        }
        Err(error) => {
            tracing::warn!(
                target: "errand",
                url = %trace_url,
                scheme,
                error = %error,
                elapsed_ms,
                "smolweb fetch failed"
            );
        }
    }
}

fn trace_url(url: &Url) -> Url {
    let mut redacted = url.clone();
    redacted.set_query(None);
    redacted.set_fragment(None);
    redacted
}

async fn fetch_url_inner(
    url: &Url,
    identity: Option<GeminiClientIdentity<'_>>,
    options: &FetchOptions,
    trust: Option<Arc<dyn TofuStore>>,
) -> Result<Response, Error> {
    match Scheme::parse(url.scheme()) {
        Some(Scheme::Gemini) => gemini::fetch(url, identity, options, trust).await,
        #[cfg(feature = "transport")]
        Some(Scheme::Gopher) => gopher::fetch(url, options).await,
        #[cfg(feature = "transport")]
        Some(Scheme::Finger) => finger::fetch(url, options).await,
        #[cfg(feature = "transport")]
        Some(Scheme::Spartan) => spartan::fetch(url, options).await,
        #[cfg(feature = "transport")]
        Some(Scheme::Nex) => nex::fetch(url, options).await,
        #[cfg(feature = "transport")]
        Some(Scheme::Guppy) => guppy::fetch(url, options).await,
        #[cfg(feature = "transport")]
        Some(Scheme::Titan) => titan::fetch(url, options, trust).await,
        #[cfg(feature = "transport")]
        Some(Scheme::Scroll) => scroll::fetch(url, options, trust).await,
        None => Err(Error::UnsupportedScheme(url.scheme().to_string())),
    }
}

pub async fn fetch_timeout(url: &str, timeout: std::time::Duration) -> Result<Response, Error> {
    let parsed = Url::parse(url).map_err(|e| Error::BadUrl(e.to_string()))?;
    fetch_url_timeout(&parsed, timeout).await
}

pub async fn fetch_url_timeout(url: &Url, timeout: std::time::Duration) -> Result<Response, Error> {
    fetch_url_with_options(
        url,
        &FetchOptions {
            timeout,
            ..FetchOptions::default()
        },
    )
    .await
}

pub async fn fetch_url_timeout_with_identity(
    url: &Url,
    identity: GeminiClientIdentity<'_>,
    timeout: std::time::Duration,
) -> Result<Response, Error> {
    fetch_url_with_identity_and_options(
        url,
        Some(identity),
        &FetchOptions {
            timeout,
            ..FetchOptions::default()
        },
    )
    .await
}

pub async fn fetch_gemini_url_streaming_timeout<F>(
    url: &Url,
    timeout: std::time::Duration,
    on_chunk: F,
) -> Result<Response, Error>
where
    F: FnMut(BodyChunk<'_>),
{
    fetch_gemini_url_streaming_with_options(
        url,
        &FetchOptions {
            timeout,
            ..FetchOptions::default()
        },
        on_chunk,
    )
    .await
}

pub async fn fetch_gemini_url_streaming_timeout_with_identity<F>(
    url: &Url,
    identity: GeminiClientIdentity<'_>,
    timeout: std::time::Duration,
    on_chunk: F,
) -> Result<Response, Error>
where
    F: FnMut(BodyChunk<'_>),
{
    fetch_gemini_url_streaming_with_identity_and_options(
        url,
        Some(identity),
        &FetchOptions {
            timeout,
            ..FetchOptions::default()
        },
        on_chunk,
    )
    .await
}

#[cfg(test)]
mod tests;
