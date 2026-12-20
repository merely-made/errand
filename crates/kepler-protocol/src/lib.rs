#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]

pub mod wire;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "tls")]
mod tls;

pub use wire::{
    CacheInfo, Header, MAX_URI, MalformedHeader, Request, Status, format_header, parse_header,
    parse_request, request_line,
};

#[cfg(feature = "client")]
pub use client::{
    ClientError, DEFAULT_PORT, DEFAULT_TLS_PORT, Limits, Options, Response, exchange,
    exchange_with_limits, exchange_with_options, fetch, fetch_with_limits, fetch_with_options,
};

#[cfg(all(test, feature = "client"))]
mod limits_tests;

#[cfg(all(test, feature = "client"))]
mod deadline_tests;
