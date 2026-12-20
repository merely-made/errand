```no_run
async fn run() -> Result<(), gopher_protocol::ClientError> {
let reply = gopher_protocol::fetch("gopher://gopher.floodgap.com/1/").await?;
if reply.mime == "application/gopher-menu" {
    for item in gopher_protocol::parse_menu(&String::from_utf8_lossy(&reply.body)) {
        println!("{:?} {}", item.kind, item.display);
    }
}
Ok(())
}
```

```rust
let menu = "1Software\t/software\tgopher.example\t70\r\niA note\t\t\t\r\n";
let items = gopher_protocol::parse_menu(menu);

assert_eq!(items[0].url.as_deref(), Some("gopher://gopher.example/1/software"));
assert_eq!(items[1].kind, gopher_protocol::GopherKind::Info);
assert!(items[1].url.is_none(), "info lines carry no resource");
```

```rust
use gopher_protocol::plus::{PlusHeader, parse_header};

assert_eq!(parse_header("+5340"), Ok(PlusHeader::Length(5340)));
assert_eq!(parse_header("+-1"), Ok(PlusHeader::PeriodTerminated));
assert_eq!(parse_header("+-2"), Ok(PlusHeader::UntilClose));
assert_eq!(parse_header("--1"), Ok(PlusHeader::Error));
assert!(parse_header("5340").is_err(), "a header must carry + or -");
```

```rust
use gopher_protocol::plus::{parse_attributes, parse_views};

let blocks = parse_attributes("+VIEWS:\n Text/plain: <10k>\n Text/plain De_DE: <15k>\n");
let views = parse_views(&blocks[0]);

assert_eq!(views[0].mime, "Text/plain");
assert_eq!(views[0].language, None);
assert_eq!(views[1].language.as_deref(), Some("De_DE"));
assert_eq!(views[1].size.as_deref(), Some("<15k>"));
```

```rust
use gopher_protocol::plus::{AskDirective, parse_attributes, parse_ask};

let blocks = parse_attributes("+ASK:\n Ask: How many volts?\n Choose: Deliver shock?\tYes\tNo\n");
let form = parse_ask(&blocks[0]);

assert!(matches!(&form[0], AskDirective::Ask { prompt, .. } if prompt == "How many volts?"));
match &form[1] {
    AskDirective::Choose { options, .. } => assert_eq!(options, &["Yes", "No"]),
    other => panic!("expected a Choose, got {other:?}"),
}
```
