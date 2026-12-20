#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]

pub mod wire;

#[cfg(feature = "client")]
pub mod client;

pub use wire::{
    DEFAULT_PORT, Database, Definition, MAX_LINE, Match, Status, is_terminator, parse_databases,
    parse_matches, parse_status, split_params, stuff, unstuff,
};

#[cfg(feature = "client")]
pub use client::{ClientError, Limits, Options, Session};
