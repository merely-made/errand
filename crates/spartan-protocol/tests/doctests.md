```no_run
async fn run() -> Result<(), spartan_protocol::ClientError> {
use spartan_protocol::{Status, fetch};

let response = fetch("spartan://spartan.mozz.us/", &Default::default()).await?;
if response.status == Status::Success {
    println!("{} bytes of {}", response.body.len(), response.meta);
}
Ok(()) }
```
