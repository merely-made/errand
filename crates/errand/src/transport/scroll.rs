use std::sync::Arc;

use url::Url;

use crate::{Error, Response, Status};

pub(crate) async fn fetch(
    url: &Url,
    options: &crate::FetchOptions,
    trust: Option<Arc<dyn gemini_protocol::TofuStore>>,
) -> Result<Response, Error> {
    let response = scroll_protocol::fetch_with_trust(
        url.as_str(),
        &[],
        false,
        &native_options(options),
        trust,
    )
    .await
    .map_err(map_error)?;
    Ok(into_errand_response(url, response))
}

pub async fn fetch_with(
    url: &str,
    languages: &[&str],
    metadata: bool,
) -> Result<scroll_protocol::Response, Error> {
    scroll_protocol::fetch(url, languages, metadata)
        .await
        .map_err(map_error)
}

fn into_errand_response(url: &Url, response: scroll_protocol::Response) -> Response {
    use scroll_protocol::{Header, Status as Scroll};
    match response.header {
        Header::Success(header) => Response {
            url: url.clone(),
            status: Status::Success,
            raw_status: Some(header.code),
            meta: header.mimetype,
            body: response.body,
        },
        Header::Meta { code, status, meta } => Response {
            url: url.clone(),
            status: match status {
                Scroll::Input => Status::Input,
                Scroll::Success => Status::Success,
                Scroll::Redirect => Status::Redirect,
                Scroll::TemporaryFailure | Scroll::PermanentFailure => Status::Failure,
                Scroll::CertificateRequired => Status::CertRequired,
            },
            raw_status: Some(code),
            meta,
            body: Vec::new(),
        },
    }
}

fn map_error(error: scroll_protocol::ClientError) -> Error {
    use scroll_protocol::ClientError as Scroll;
    match error {
        Scroll::BadUrl(message) => Error::BadUrl(message),
        Scroll::Connect(message) => Error::Connect(message),
        Scroll::Io(message) => Error::Io(message),
        Scroll::Timeout => Error::Timeout,
        Scroll::Protocol(message) => Error::Protocol(message),
        Scroll::CertificateChanged { host, pinned, seen } => {
            Error::CertificateChanged { host, pinned, seen }
        }
    }
}

pub async fn fetch_with_options(
    url: &str,
    languages: &[&str],
    metadata: bool,
    options: &crate::FetchOptions,
) -> Result<scroll_protocol::Response, Error> {
    scroll_protocol::fetch_with_options(url, languages, metadata, &native_options(options))
        .await
        .map_err(map_error)
}

pub(crate) fn native_options(
    options: &crate::FetchOptions,
) -> scroll_protocol::client::FetchOptions {
    scroll_protocol::client::FetchOptions {
        timeout: options.timeout,
        max_request_bytes: options.max_request_bytes,
        max_header_line_bytes: options.max_header_line_bytes,
        max_body_bytes: options.max_body_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scroll_protocol::{Header, finish_success};

    #[test]
    fn a_success_keeps_its_udc_code_and_mimetype() {
        let response = into_errand_response(
            &Url::parse("scroll://example.net/").unwrap(),
            scroll_protocol::Response {
                header: Header::Success(finish_success(
                    27,
                    "text/scroll".into(),
                    "Author",
                    "2025-07-23T20:50:51Z",
                    "",
                )),
                body: b"# Title\n".to_vec(),
            },
        );
        assert_eq!(response.status, Status::Success);
        assert_eq!(response.raw_status, Some(27), "the UDC class survives");
        assert_eq!(response.mime(), Some("text/scroll"));
        assert_eq!(response.body, b"# Title\n");
    }

    #[test]
    fn the_other_classes_map_like_geminis() {
        let response = into_errand_response(
            &Url::parse("scroll://example.net/").unwrap(),
            scroll_protocol::Response {
                header: Header::Meta {
                    code: 51,
                    status: scroll_protocol::Status::PermanentFailure,
                    meta: "gone".into(),
                },
                body: Vec::new(),
            },
        );
        assert_eq!(response.status, Status::Failure);
        assert_eq!(response.raw_status, Some(51));
    }
}
