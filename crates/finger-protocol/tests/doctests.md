```no_run
async fn run() -> Result<(), finger_protocol::ClientError> {
let reply = finger_protocol::fetch("finger://example.org/alice").await?;
println!("{}", reply.text());
Ok(())
}
```

```rust
use finger_protocol::Query;

assert_eq!(Query::user("alice").wire(), "alice\r\n");
assert_eq!(Query::user("alice").verbose().wire(), "/W alice\r\n");
assert_eq!(Query::default().wire(), "\r\n");
```

```rust
use finger_protocol::webfinger::{acct, request_url, parse};

let url = request_url("example.social", &acct("alice", "example.social"), &["self"]);
assert_eq!(
    url,
    "https://example.social/.well-known/webfinger\
     ?resource=acct%3Aalice%40example.social&rel=self"
);

let jrd = parse(r#"{"subject":"acct:alice@example.social",
    "links":[{"rel":"self","type":"application/activity+json",
              "href":"https://example.social/users/alice"}]}"#).unwrap();
assert_eq!(jrd.link("self").unwrap().href.as_deref(),
           Some("https://example.social/users/alice"));
```

```rust
assert_eq!(finger_protocol::webfinger::acct("bob", "example.com"),
           "acct:bob@example.com");
```
