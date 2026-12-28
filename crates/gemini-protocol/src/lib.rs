#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]

pub mod gemtext;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;
#[cfg(feature = "tls")]
pub mod titan;
#[cfg(feature = "client-tls")]
mod tls;
#[cfg(feature = "client-tls")]
pub mod tofu;

pub use gemtext::{GemLine, parse as parse_gemtext};

#[cfg(feature = "client")]
pub use client::{
    ClientError, DEFAULT_PORT, FetchOptions, Response, ResponseHead, Status, exchange,
    exchange_streaming, exchange_streaming_with_options, exchange_with_options, parse_response,
};
#[cfg(feature = "tls")]
pub use titan::{DEFAULT_MAX_RESPONSE_BYTES, UploadOptions, upload_with_options};

#[cfg(feature = "client-tls")]
pub use client::{
    ClientIdentity, fetch, fetch_url_streaming, fetch_url_streaming_with_identity,
    fetch_url_streaming_with_trust, fetch_url_with_identity, tofu_connect, tofu_connect_with_trust,
};
#[cfg(feature = "client-tls")]
pub use tofu::{InMemoryTofu, PermissiveTofu, TofuStore, set_trust_store, trust_store};

#[cfg(feature = "server")]
pub use server::{Reply, ServerConfig, acceptor, serve};
