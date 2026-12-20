#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
pub const GUPPY_PORT: u16 = 6775;

pub const MAX_REQUEST_BYTES: usize = 2048;

pub const MAX_SEQ: u32 = 2_147_483_647;

pub const MIN_SEQ: u32 = 6;

mod client;
mod packet;
mod server;

pub use client::{ClientError, FetchOptions, fetch};
pub use packet::{Packet, parse_packet};
pub use server::{FileHandler, Handler, Request, ServerConfig, serve};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuppyResponse {
    Success { mime: String, body: Vec<u8> },
    Prompt { text: String },
    Redirect { target: String },
    Error { message: String },
}
