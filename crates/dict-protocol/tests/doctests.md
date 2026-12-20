```no_run
async fn run() -> Result<(), dict_protocol::ClientError> {
let mut session = dict_protocol::Session::connect("dict.org", None).await?;

for definition in session.define("*", "smolweb").await? {
    println!("[{}] {}", definition.database, definition.text.join("\n"));
}
session.quit().await?;
Ok(())
}
```
