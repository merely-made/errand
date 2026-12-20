```no_run
async fn run() -> Result<(), guppy_protocol::ClientError> {
use guppy_protocol::{GuppyResponse, fetch};

match fetch("guppy://guppy.mozz.us/", &Default::default()).await? {
    GuppyResponse::Success { mime, body } => {
        println!("{} bytes of {mime}", body.len());
    }
    other => println!("{other:?}"),
}
Ok(()) }
```
