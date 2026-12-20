```no_run
async fn run() -> Result<(), fsp_protocol::ClientError> {
let mut session = fsp_protocol::Session::connect("fsp.example", None).await?;

for entry in session.list("/pub").await? {
    println!("{:?} {} ({} bytes)", entry.kind, entry.name, entry.size);
}
let bytes = session.get_file("/pub/readme.txt").await?;
session.bye().await?;
Ok(())
}
```

```rust
use fsp_protocol::wire::{Direction, checksum};

let packet = [0x41, 0x00, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0];
assert_ne!(
    checksum(&packet, Direction::ServerToClient),
    checksum(&packet, Direction::ClientToServer)
);
```
