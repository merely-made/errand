use url::Url;

use crate::{Error, Response, Status};

pub(crate) async fn fetch(url: &Url, options: &crate::FetchOptions) -> Result<Response, Error> {
    let reply = gopher_protocol::fetch_with_options(url.as_str(), &native_options(options))
        .await
        .map_err(map_error)?;
    Ok(Response {
        url: url.clone(),
        status: Status::Success,
        raw_status: None,
        meta: reply.mime,
        body: reply.body,
    })
}

fn map_error(error: gopher_protocol::ClientError) -> Error {
    use gopher_protocol::ClientError as Gopher;
    match error {
        Gopher::BadUrl(message) => Error::BadUrl(message),
        Gopher::Connect(message) => Error::Connect(message),
        Gopher::Io(message) => Error::Io(message),
        Gopher::Timeout => Error::Timeout,
        Gopher::Protocol(message) => Error::Protocol(message),
        Gopher::BadPlusHeader(message) | Gopher::PlusError(message) => Error::Protocol(message),
    }
}

pub(crate) fn native_options(
    options: &crate::FetchOptions,
) -> gopher_protocol::client::FetchOptions {
    gopher_protocol::client::FetchOptions {
        timeout: options.timeout,
        max_request_bytes: options.max_request_bytes,
        max_header_line_bytes: options.max_header_line_bytes,
        max_body_bytes: options.max_body_bytes,
    }
}
