#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]

pub mod menu;
pub mod plus;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;
#[cfg(feature = "tls")]
mod tls;

pub use menu::{GopherItem, GopherKind, GopherPlus, parse as parse_menu};
pub use plus::{AskDirective, AttributeBlock, PlusHeader, PlusRequest, View};

#[cfg(feature = "server")]
pub use server::{ServerConfig, serve};

#[cfg(feature = "client")]
pub use client::{
    ClientError, DEFAULT_PORT, FetchOptions, PlusReply, Response, fetch, fetch_attributes,
    fetch_attributes_with_options, fetch_directory_attributes,
    fetch_directory_attributes_with_options, fetch_plus, fetch_plus_with_options, fetch_url_over,
    fetch_with_options, mime_for_item_type,
};
