pub mod adapt;
pub mod dir;
pub mod project;

pub use dir::Directory;

use std::future::Future;

use crate::Scheme;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRequest {
    pub scheme: Scheme,
    pub path: String,
    pub query: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Directory,
    Text,
    Search,
    Image,
    Sound,
    Binary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub display: String,
    pub target: String,
    pub kind: EntryKind,
}

impl Entry {
    pub fn new(display: impl Into<String>, target: impl Into<String>, kind: EntryKind) -> Self {
        Self {
            display: display.into(),
            target: target.into(),
            kind,
        }
    }

    pub fn is_absolute(&self) -> bool {
        self.target.contains("://")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub title: Option<String>,
    pub preamble: Vec<String>,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Document { mime: String, body: Vec<u8> },
    Listing(Listing),
    NeedsInput { prompt: String },
    Redirect { target: String },
}

impl Item {
    pub fn gemtext(body: impl Into<Vec<u8>>) -> Self {
        Self::Document {
            mime: "text/gemini".into(),
            body: body.into(),
        }
    }

    pub fn text(body: impl Into<String>) -> Self {
        Self::Document {
            mime: "text/plain".into(),
            body: body.into().into_bytes(),
        }
    }
}

pub trait Source: Send + Sync + 'static {
    fn get(&self, request: &SourceRequest) -> impl Future<Output = Option<Item>> + Send;
}

impl<F, Fut> Source for F
where
    F: Fn(&SourceRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Option<Item>> + Send,
{
    fn get(&self, request: &SourceRequest) -> impl Future<Output = Option<Item>> + Send {
        self(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_absolute_target_is_recognised() {
        assert!(Entry::new("Elsewhere", "gemini://other.test/", EntryKind::Text).is_absolute());
        assert!(!Entry::new("Here", "/page.gmi", EntryKind::Text).is_absolute());
    }

    #[tokio::test]
    async fn a_closure_is_a_source() {
        let source = |request: &SourceRequest| {
            let path = request.path.clone();
            async move { (path == "/hi").then(|| Item::text("hello")) }
        };
        let found = source
            .get(&SourceRequest {
                scheme: Scheme::Gemini,
                path: "/hi".into(),
                query: None,
            })
            .await;
        assert_eq!(found, Some(Item::text("hello")));

        let missing = source
            .get(&SourceRequest {
                scheme: Scheme::Gemini,
                path: "/nope".into(),
                query: None,
            })
            .await;
        assert_eq!(missing, None);
    }

    #[tokio::test]
    async fn a_directory_is_served_and_fetched_over_gopher() {
        use std::sync::Arc;

        let root = std::env::temp_dir().join(format!("errand-serve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("notes")).unwrap();
        std::fs::write(
            root.join("hello.txt"),
            b"well met
",
        )
        .unwrap();
        std::fs::write(
            root.join("notes").join("a.gmi"),
            b"# A
",
        )
        .unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let handler = adapt::gopher(Arc::new(Directory::new(&root)), "127.0.0.1", port);
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let _ = gopher_protocol::serve(
                listener,
                handler,
                gopher_protocol::ServerConfig::default(),
                async {
                    let _ = stopped.await;
                },
            )
            .await;
        });

        let page = gopher_protocol::fetch(&format!("gopher://127.0.0.1:{port}/0hello.txt"))
            .await
            .unwrap();
        assert_eq!(
            page.body,
            b"well met
"
        );

        let menu = gopher_protocol::fetch(&format!("gopher://127.0.0.1:{port}/1"))
            .await
            .unwrap();
        let items = gopher_protocol::parse_menu(&String::from_utf8_lossy(&menu.body));
        let displays: Vec<_> = items.iter().map(|i| i.display.as_str()).collect();
        assert!(displays.contains(&"notes/"), "got {displays:?}");
        assert!(displays.contains(&"hello.txt"), "got {displays:?}");

        let first_resource = items.iter().find(|i| i.url.is_some()).unwrap();
        assert_eq!(first_resource.display, "notes/");

        let missing = gopher_protocol::fetch(&format!("gopher://127.0.0.1:{port}/0nope.txt"))
            .await
            .unwrap();
        let items = gopher_protocol::parse_menu(&String::from_utf8_lossy(&missing.body));
        assert_eq!(items[0].kind, gopher_protocol::GopherKind::Error);

        let escaped =
            gopher_protocol::fetch(&format!("gopher://127.0.0.1:{port}/0../../etc/hosts"))
                .await
                .unwrap();
        let items = gopher_protocol::parse_menu(&String::from_utf8_lossy(&escaped.body));
        assert_eq!(items[0].kind, gopher_protocol::GopherKind::Error);

        let _ = stop.send(());
        let _ = server.await;
        let _ = std::fs::remove_dir_all(&root);
    }
}
