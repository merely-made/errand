```no_run
async fn run() -> Result<(), nex_protocol::ClientError> {
let body = nex_protocol::fetch("nex://nightfall.city/", &Default::default()).await?;
println!("{}", String::from_utf8_lossy(&body));
Ok(()) }
```
