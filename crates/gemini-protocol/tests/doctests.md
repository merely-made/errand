```rust
use gemini_protocol::gemtext::{GemLine, parse};

let doc = parse("# Title\n=> gemini://example.org/ A link\n* an item\n");

assert!(matches!(&doc[0], GemLine::Heading { level: 1, .. }));
assert!(matches!(&doc[1], GemLine::Link { url, .. } if url == "gemini://example.org/"));
```
