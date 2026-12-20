use url::Url;

use crate::{Error, Response, Status};

pub(crate) async fn fetch(url: &Url, options: &crate::FetchOptions) -> Result<Response, Error> {
    let reply = finger_protocol::fetch_with_options(url.as_str(), &native_options(options))
        .await
        .map_err(map_error)?;
    Ok(Response {
        url: url.clone(),
        status: Status::Success,
        raw_status: None,
        meta: "text/plain".to_string(),
        body: reply.body,
    })
}

fn map_error(error: finger_protocol::ClientError) -> Error {
    use finger_protocol::ClientError as Finger;
    match error {
        Finger::BadUrl(message) => Error::BadUrl(message),
        Finger::Connect(message) => Error::Connect(message),
        Finger::Io(message) => Error::Io(message),
        Finger::Timeout => Error::Timeout,
        Finger::Protocol(message) => Error::Protocol(message),
    }
}

pub(crate) fn native_options(
    options: &crate::FetchOptions,
) -> finger_protocol::client::FetchOptions {
    finger_protocol::client::FetchOptions {
        timeout: options.timeout,
        max_request_bytes: options.max_request_bytes,
        max_header_line_bytes: options.max_header_line_bytes,
        max_body_bytes: options.max_body_bytes,
    }
}
