#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]

pub mod wire;

#[cfg(feature = "client")]
pub mod client;

pub use wire::{
    Command, DEFAULT_PORT, DecodeError, DirEntry, Direction, DirectoryBlock,
    DirectoryLimitExceeded, EntryKind, HEADER_LEN, Header, MAX_PAYLOAD, Packet, checksum, decode,
    encode, parse_directory, parse_directory_bounded,
};

#[cfg(feature = "client")]
pub use client::{ClientError, Limits, Options, Session};
