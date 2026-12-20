```no_run
async fn run() -> Result<(), errand::Error> {
let page = errand::fetch("gemini://geminiprotocol.net/").await?;
if page.status == errand::Status::Success {
    println!("{} bytes of {}", page.body.len(), page.mime().unwrap_or("?"));
}
Ok(()) }
```
