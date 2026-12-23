#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]

pub mod scrolltext;
pub mod wire;

#[cfg(feature = "client")]
pub mod client;

#[cfg(feature = "server")]
pub mod server;

pub use scrolltext::{Polarity, Relation, ScrollLine, Span, SpanKind, spans};
pub use wire::{
    DEFAULT_PORT, Header, MalformedHeader, MalformedReply, Reply, Request, ResponseLimits, Status,
    SuccessHeader, UdcClass, finish_success, parse_request, parse_status_line, request_line,
};

#[cfg(feature = "client")]
pub use client::{ClientError, FetchOptions, Response, exchange, exchange_with_options};

#[cfg(feature = "tls")]
pub use client::{fetch, fetch_with_options, fetch_with_trust};
