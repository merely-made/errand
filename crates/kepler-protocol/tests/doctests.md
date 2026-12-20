```rust
use kepler_protocol::{Header, parse_header};

let header = parse_header("20 1548 1777745482 1777759482 text/markdown").unwrap();
let Header::Success { cache, mimetype, .. } = header else { unreachable!() };

assert_eq!(cache.length, 1548);
assert_eq!(mimetype, "text/markdown");
```

```rust
assert_eq!(
    kepler_protocol::request_line("keplers://example.net/index.md", 0, "en"),
    "keplers://example.net/index.md 0 en\r\n"
);
```

```rust
use kepler_protocol::{Header, parse_header};

let header = parse_header("20 1548 1777745482 1777759482 text/markdown").unwrap();
match header {
    Header::Success { code, cache, mimetype } => {
        assert_eq!(code, 20);
        assert_eq!(cache.length, 1548);
        assert_eq!(cache.expires, 1777759482);
        assert_eq!(mimetype, "text/markdown");
    }
    other => panic!("expected a success, got {other:?}"),
}
```
