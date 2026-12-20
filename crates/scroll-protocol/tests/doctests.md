```no_run
#[cfg(feature = "tls")]
async fn run() -> Result<(), scroll_protocol::ClientError> {
let page = scroll_protocol::fetch("scroll://example.net/", &["en"], false).await?;

if let scroll_protocol::Header::Success(header) = &page.header {
    println!("{} by {:?}", header.mimetype, header.author);
    for line in scroll_protocol::scrolltext::parse(&String::from_utf8_lossy(&page.body)) {
        println!("{line:?}");
    }
}
Ok(())
}
```

```rust
assert_eq!(
    scroll_protocol::request_line("scroll://example.net/page.scroll", &["en-US", "en"], false),
    "scroll://example.net/page.scroll en-US,en\r\n"
);
assert_eq!(
    scroll_protocol::request_line("scroll://example.net/page.scroll", &["en"], true),
    "scroll://example.net/page.scroll +en\r\n"
);
```
