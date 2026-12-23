# Errand

Experimental Rust implementations of small-web protocols and a scheme-routed
client/server dispatcher (`errand`), promoted from Mere / Smolweb on
2026-10-19 with source history, crate names, and licenses preserved. Each
protocol crate keeps an independent wire codec and grammar so callers can use a
single protocol without pulling in the rest.

## Workspace

| Crate | Path | Protocol / role |
| --- | --- | --- |
| `errand` | [`crates/errand`](crates/errand) | Scheme-routed multi-protocol client and server integration |
| `gemini-protocol` | [`crates/gemini-protocol`](crates/gemini-protocol) | Gemini client/server wire framing and TLS helpers |
| `gopher-protocol` | [`crates/gopher-protocol`](crates/gopher-protocol) | Gopher menu and resource protocol |
| `spartan-protocol` | [`crates/spartan-protocol`](crates/spartan-protocol) | Spartan request/response protocol |
| `scroll-protocol` | [`crates/scroll-protocol`](crates/scroll-protocol) | Scroll protocol and metadata headers |
| `misfin` | [`crates/misfin`](crates/misfin) | Misfin federated messaging protocol (selectable TLS providers) |
| `nex-protocol` | [`crates/nex-protocol`](crates/nex-protocol) | Nex plain-directory protocol |
| `guppy-protocol` | [`crates/guppy-protocol`](crates/guppy-protocol) | Guppy UDP protocol |
| `scorpion-protocol` | [`crates/scorpion-protocol`](crates/scorpion-protocol) | Scorpion protocol |
| `kepler-protocol` | [`crates/kepler-protocol`](crates/kepler-protocol) | Kepler protocol |
| `finger-protocol` | [`crates/finger-protocol`](crates/finger-protocol) | Finger query/response protocol |
| `dict-protocol` | [`crates/dict-protocol`](crates/dict-protocol) | DICT (RFC 2229) dictionary client/protocol |
| `fsp-protocol` | [`crates/fsp-protocol`](crates/fsp-protocol) | File Service Protocol (FSP) |
| `text-protocol` | [`crates/text-protocol`](crates/text-protocol) | Plain-text protocol helpers |

Design notes and source-split plans live in
[`design_docs/DOC_README.md`](design_docs/DOC_README.md).

## Build and check

```sh
cargo test --workspace
```

Builds on stable Rust (`rust-toolchain.toml`, MSRV 1.97.1). `Cargo.lock` is
untracked (`house resolved show <commit>`); enable commit hooks with
`prek install` and run `prek run --all-files`.

## License

Individual protocol crates retain their MIT licenses (with crates.io name
stewardship offered to the respective protocol authors); `errand` is licensed
under MPL-2.0 ([`crates/errand/LICENSE`](crates/errand/LICENSE)).

---

*This readme is periodically refreshed with an automated workflow. I edit as needed but take it with a grain of salt!*
