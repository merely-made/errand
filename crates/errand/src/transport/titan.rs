use std::sync::Arc;

use url::Url;

use super::gemini::map_error;
use crate::{Error, Response};

pub(crate) async fn fetch(
    url: &Url,
    options: &crate::FetchOptions,
    trust: Option<Arc<dyn gemini_protocol::TofuStore>>,
) -> Result<Response, Error> {
    let response = gemini_protocol::titan::upload_with_trust(
        url,
        &[],
        "",
        None,
        None,
        &super::gemini::native_options(options),
        trust,
    )
    .await
    .map_err(map_error)?;
    Ok(super::gemini::into_errand_response(url, response))
}

pub async fn upload(
    url: &Url,
    body: &[u8],
    mime: &str,
    token: Option<&str>,
) -> Result<Response, Error> {
    let response = gemini_protocol::titan::upload(url, body, mime, token)
        .await
        .map_err(map_error)?;
    Ok(super::gemini::into_errand_response(url, response))
}

pub async fn upload_with_identity(
    url: &Url,
    body: &[u8],
    mime: &str,
    token: Option<&str>,
    identity: crate::GeminiClientIdentity<'_>,
) -> Result<Response, Error> {
    let response = gemini_protocol::titan::upload_with_identity(url, body, mime, token, identity)
        .await
        .map_err(map_error)?;
    Ok(super::gemini::into_errand_response(url, response))
}

pub async fn upload_with_options(
    url: &Url,
    body: &[u8],
    mime: &str,
    token: Option<&str>,
    options: &crate::FetchOptions,
) -> Result<Response, Error> {
    upload_bounded(url, body, mime, token, None, options).await
}
pub async fn upload_with_identity_and_options(
    url: &Url,
    body: &[u8],
    mime: &str,
    token: Option<&str>,
    identity: crate::GeminiClientIdentity<'_>,
    options: &crate::FetchOptions,
) -> Result<Response, Error> {
    upload_bounded(url, body, mime, token, Some(identity), options).await
}
async fn upload_bounded(
    url: &Url,
    body: &[u8],
    mime: &str,
    token: Option<&str>,
    identity: Option<crate::GeminiClientIdentity<'_>>,
    options: &crate::FetchOptions,
) -> Result<Response, Error> {
    let response = gemini_protocol::titan::upload_with_fetch_options(
        url,
        body,
        mime,
        token,
        identity,
        &super::gemini::native_options(options),
    )
    .await
    .map_err(map_error)?;
    Ok(super::gemini::into_errand_response(url, response))
}
