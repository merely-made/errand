```rust
use scorpion_protocol::{Request, Header, Status};

let request = Request::receive("scorpion://example.com/");
assert_eq!(request.to_wire(), b"R scorpion://example.com/\r\n");

let header = Header::parse("20 1234 text/plain").unwrap();
assert_eq!(header.status, Status::OK);
assert!(header.status.has_body());
```
