```rust
use text_protocol::{Line, parse_body};

let body = "hello\n=> text://example.org/a.txt rel=license CC0-1.0\n";
let lines = parse_body(body);

assert_eq!(lines[0], Line::Text("hello".into()));
let Line::Link(link) = &lines[1] else { panic!() };
assert_eq!(link.url, "text://example.org/a.txt");
assert_eq!(link.attributes[0], ("rel".into(), "license".into()));
assert_eq!(link.label.as_deref(), Some("CC0-1.0"));
```
