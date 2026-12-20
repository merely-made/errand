use std::io;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::MAX_REQUEST_LINE;
use crate::document::Block;
use crate::request::{Parameter, Range, Request, Subprotocol};
use crate::response::{Header, Size};
use crate::status::Status;

#[derive(Clone, Debug)]
pub enum Reply {
    Content {
        body: Vec<u8>,
        media_type: String,
        version: Option<String>,
    },
    Partial {
        body: Vec<u8>,
        total: u64,
        media_type: String,
    },
    Redirect {
        url: String,
        permanent: bool,
    },
    Input(String),
    Status(Status, String),
}

impl Reply {
    pub fn document(blocks: &[Block]) -> Result<Self, crate::document::DocumentError> {
        Ok(Self::Content {
            body: crate::document::encode(blocks)?,
            media_type: "application/x-scorpion".to_string(),
            version: None,
        })
    }

    pub fn text(body: impl Into<String>) -> Self {
        Self::Content {
            body: body.into().into_bytes(),
            media_type: "text/plain;charset=utf-8".to_string(),
            version: None,
        }
    }

    pub fn not_found() -> Self {
        Self::Status(Status::NOT_FOUND, "not found".to_string())
    }

    fn render(&self) -> (Header, &[u8]) {
        match self {
            Self::Content {
                body,
                media_type,
                version,
            } => {
                let mut parameters = vec![
                    Size::Known(body.len() as u64).to_string(),
                    media_type.clone(),
                ];
                if let Some(version) = version {
                    parameters.push(version.clone());
                }
                (
                    Header {
                        status: Status::OK,
                        parameters,
                    },
                    body,
                )
            }
            Self::Partial {
                body,
                total,
                media_type,
            } => (
                Header {
                    status: Status::PARTIAL,
                    parameters: vec![total.to_string(), media_type.clone()],
                },
                body,
            ),
            Self::Redirect { url, permanent } => (
                Header {
                    status: if *permanent {
                        Status::PERMANENT_REDIRECT
                    } else {
                        Status::TEMPORARY_REDIRECT
                    },
                    parameters: vec![url.clone()],
                },
                &[],
            ),
            Self::Input(prompt) => (
                Header {
                    status: Status::INPUT,
                    parameters: vec![prompt.clone()],
                },
                &[],
            ),
            Self::Status(status, message) => (
                Header {
                    status: *status,
                    parameters: if message.is_empty() {
                        Vec::new()
                    } else {
                        vec![message.clone()]
                    },
                },
                &[],
            ),
        }
    }
}

pub trait Source: Send + Sync {
    fn receive(&self, url: &str, range: Option<Range>) -> impl Future<Output = Reply> + Send;

    fn meta(&self, _url: &str, _desired_type: Option<&str>) -> impl Future<Output = Reply> + Send {
        async { Reply::Status(Status::BAD_REQUEST, "meta is not implemented".into()) }
    }

    fn send(&self, _url: &str, _parameter: &Parameter) -> impl Future<Output = Reply> + Send {
        async { Reply::Status(Status::BAD_REQUEST, "send is not implemented".into()) }
    }

    fn interactive(&self, _url: &str, _capabilities: &str) -> impl Future<Output = Reply> + Send {
        async { Reply::Status(Status::BAD_REQUEST, "interactive is not implemented".into()) }
    }
}

pub async fn serve_connection<S, Src>(
    stream: &mut S,
    source: &Src,
) -> Result<Option<Request>, io::Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
    Src: Source,
{
    let line = read_request_line(stream, MAX_REQUEST_LINE).await?;

    let request = match Request::parse(&line) {
        Ok(request) => request,
        Err(error) => {
            write_reply(
                stream,
                &Reply::Status(Status::BAD_REQUEST, error.to_string()),
            )
            .await?;
            return Ok(None);
        }
    };

    let reply = match (&request.subprotocol, &request.parameter) {
        (Subprotocol::Receive, Parameter::Range(range)) => {
            source.receive(&request.url, Some(*range)).await
        }
        (Subprotocol::Receive, _) => source.receive(&request.url, None).await,
        (Subprotocol::Meta, Parameter::DesiredType(kind)) => {
            source.meta(&request.url, Some(kind)).await
        }
        (Subprotocol::Meta, _) => source.meta(&request.url, None).await,
        (Subprotocol::Send, parameter) => source.send(&request.url, parameter).await,
        (Subprotocol::Interactive, Parameter::Capabilities(codes)) => {
            source.interactive(&request.url, codes).await
        }
        (Subprotocol::Interactive, _) => source.interactive(&request.url, "").await,
    };

    write_reply(stream, &reply).await?;
    Ok(Some(request))
}

pub async fn serve_connection_until_shutdown<S, Src, Shutdown>(
    stream: &mut S,
    source: &Src,
    shutdown: Shutdown,
) -> Result<Option<Request>, io::Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
    Src: Source,
    Shutdown: Future<Output = ()>,
{
    tokio::select! {
        biased;
        _ = shutdown => Err(io::Error::new(io::ErrorKind::Interrupted, "Scorpion exchange interrupted")),
        result = serve_connection(stream, source) => result,
    }
}

pub async fn write_reply<S>(stream: &mut S, reply: &Reply) -> Result<(), io::Error>
where
    S: AsyncWrite + Unpin,
{
    let (header, body) = reply.render();
    stream.write_all(&header.to_wire()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

async fn read_request_line<S>(stream: &mut S, max: usize) -> Result<String, io::Error>
where
    S: AsyncRead + Unpin,
{
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if stream.read(&mut byte).await? == 0 {
            if line.is_empty() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        if line.len() >= max {
            return Err(io::Error::other(
                "request line exceeds the permitted length",
            ));
        }
        line.push(byte[0]);
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| io::Error::other("request line is not valid UTF-8"))
}

#[cfg(all(test, feature = "client"))]
mod tests {
    use super::*;
    use crate::client::{Limits, exchange};
    use tokio::io::duplex;

    struct Fixture;

    impl Source for Fixture {
        async fn receive(&self, url: &str, range: Option<Range>) -> Reply {
            if url.ends_with("/missing") {
                return Reply::not_found();
            }
            let body = b"0123456789".to_vec();
            let Some(range) = range else {
                return Reply::Content {
                    body,
                    media_type: "text/plain".into(),
                    version: None,
                };
            };
            let end = range.end.map_or(body.len(), |e| e as usize).min(body.len());
            let start = (range.start as usize).min(end);
            Reply::Partial {
                body: body[start..end].to_vec(),
                total: body.len() as u64,
                media_type: "text/plain".into(),
            }
        }
    }

    async fn ask(request: Request) -> crate::client::Response {
        let (mut client_side, mut server_side) = duplex(64 * 1024);
        tokio::spawn(async move {
            serve_connection(&mut server_side, &Fixture).await.unwrap();
            drop(server_side);
        });
        exchange(&mut client_side, &request, Limits::default())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_plain_receive_is_served() {
        let response = ask(Request::receive("scorpion://example.com/file")).await;
        assert_eq!(response.header.status, Status::OK);
        assert_eq!(response.text(), Some("0123456789"));
    }

    #[tokio::test]
    async fn a_range_reply_reports_the_whole_file_size() {
        let response = ask(Request::receive_range(
            "scorpion://example.com/file",
            Range::new(3, 9),
        ))
        .await;
        assert_eq!(response.header.status, Status::PARTIAL);
        assert_eq!(response.text(), Some("345678"), "end is exclusive");
        assert_eq!(
            response.header.success().unwrap().unwrap().size,
            Size::Known(10),
            "a 21 declares the entire file, not the range"
        );
    }

    #[tokio::test]
    async fn an_unimplemented_subprotocol_refuses_in_the_prescribed_way() {
        for request in [
            Request::send("scorpion://example.com/file", None),
            Request::interactive("scorpion://example.com/shell", None),
            Request::meta("scorpion://example.com/file"),
        ] {
            let response = ask(request.clone()).await;
            assert_eq!(
                response.header.status,
                Status::BAD_REQUEST,
                "{} should refuse cleanly",
                request.subprotocol
            );
            assert!(response.body.is_empty());
        }
    }

    #[tokio::test]
    async fn a_malformed_request_still_gets_a_well_formed_answer() {
        let (mut client_side, mut server_side) = duplex(4096);
        tokio::spawn(async move {
            let served = serve_connection(&mut server_side, &Fixture).await.unwrap();
            assert!(served.is_none(), "nothing valid was served");
            drop(server_side);
        });
        client_side
            .write_all(b"R /relative/path\r\n")
            .await
            .unwrap();
        client_side.flush().await.unwrap();

        let response = crate::client::read_response(&mut client_side, Limits::default(), None)
            .await
            .unwrap();
        assert_eq!(response.header.status, Status::BAD_REQUEST);
    }

    #[tokio::test]
    async fn a_source_can_answer_with_a_scorpion_document() {
        use crate::document::{BlockType, Encoding};
        let blocks = vec![
            Block {
                block_type: BlockType::Heading(1),
                encoding: Encoding::Pc,
                attribute: b"top".to_vec(),
                body: b"Title".to_vec(),
            },
            Block::new(BlockType::Paragraph, Encoding::Pc, b"Body text.".to_vec()),
        ];
        let reply = Reply::document(&blocks).unwrap();
        let (header, body) = reply.render();
        assert_eq!(header.status, Status::OK);
        assert_eq!(crate::document::parse(body).unwrap(), blocks);
    }
}

#[cfg(test)]
#[path = "server_shutdown_tests.rs"]
mod server_shutdown_tests;
