use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};
use url::Url;

use crate::{Error, Response, Status};

pub(crate) async fn fetch(
    url: &Url,
    identity: Option<gemini_protocol::ClientIdentity<'_>>,
    options: &crate::FetchOptions,
    trust: Option<Arc<dyn gemini_protocol::TofuStore>>,
) -> Result<Response, Error> {
    let response = gemini_protocol::client::fetch_url_streaming_with_trust(
        url,
        identity,
        &native_options(options),
        trust,
        |_, _| {},
    )
    .await
    .map_err(map_error)?;
    Ok(into_errand_response(url, response))
}

pub(crate) async fn fetch_streaming<F>(
    url: &Url,
    identity: Option<gemini_protocol::ClientIdentity<'_>>,
    options: &crate::FetchOptions,
    on_chunk: F,
) -> Result<Response, Error>
where
    F: FnMut(&gemini_protocol::ResponseHead, &[u8]),
{
    let response = gemini_protocol::client::fetch_url_streaming_with_options(
        url,
        identity,
        &native_options(options),
        on_chunk,
    )
    .await
    .map_err(map_error)?;
    Ok(into_errand_response(url, response))
}

pub async fn exchange<S>(url: &Url, stream: &mut S) -> Result<Response, Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let response = gemini_protocol::exchange(url, stream)
        .await
        .map_err(map_error)?;
    Ok(into_errand_response(url, response))
}

pub(crate) fn into_errand_response(url: &Url, response: gemini_protocol::Response) -> Response {
    use gemini_protocol::Status as Gemini;
    Response {
        url: url.clone(),
        status: match response.status {
            Gemini::Input => Status::Input,
            Gemini::Success => Status::Success,
            Gemini::Redirect => Status::Redirect,
            Gemini::TemporaryFailure | Gemini::PermanentFailure => Status::Failure,
            Gemini::CertificateRequired => Status::CertRequired,
        },
        raw_status: Some(response.code),
        meta: response.meta,
        body: response.body,
    }
}

pub(crate) fn map_error(error: gemini_protocol::ClientError) -> Error {
    use gemini_protocol::ClientError as Gemini;
    match error {
        Gemini::BadUrl(message) => Error::BadUrl(message),
        Gemini::Connect(message) => Error::Connect(message),
        Gemini::Io(message) => Error::Io(message),
        Gemini::Timeout => Error::Timeout,
        Gemini::Protocol(message) => Error::Protocol(message),
        Gemini::CertificateChanged { host, pinned, seen } => {
            Error::CertificateChanged { host, pinned, seen }
        }
    }
}

pub(crate) fn native_options(
    options: &crate::FetchOptions,
) -> gemini_protocol::client::FetchOptions {
    gemini_protocol::client::FetchOptions {
        timeout: options.timeout,
        max_request_bytes: options.max_request_bytes,
        max_header_line_bytes: options.max_header_line_bytes,
        max_body_bytes: options.max_body_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(status: gemini_protocol::Status, code: u8) -> Response {
        into_errand_response(
            &Url::parse("gemini://example.org/").unwrap(),
            gemini_protocol::Response {
                status,
                code,
                meta: "text/gemini".into(),
                body: Vec::new(),
            },
        )
    }

    #[test]
    fn both_failure_classes_flatten_but_the_code_survives() {
        let temporary = response(gemini_protocol::Status::TemporaryFailure, 44);
        assert_eq!(temporary.status, Status::Failure);
        assert_eq!(temporary.raw_status, Some(44));

        let permanent = response(gemini_protocol::Status::PermanentFailure, 51);
        assert_eq!(permanent.status, Status::Failure);
        assert_eq!(permanent.raw_status, Some(51));
    }

    #[test]
    fn the_other_classes_map_one_to_one() {
        assert_eq!(
            response(gemini_protocol::Status::Success, 20).status,
            Status::Success
        );
        assert_eq!(
            response(gemini_protocol::Status::Input, 10).status,
            Status::Input
        );
        assert_eq!(
            response(gemini_protocol::Status::Redirect, 31).status,
            Status::Redirect
        );
        assert_eq!(
            response(gemini_protocol::Status::CertificateRequired, 60).status,
            Status::CertRequired
        );
    }
}
