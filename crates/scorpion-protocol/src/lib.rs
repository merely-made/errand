#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod document;
pub mod request;
pub mod response;
pub mod status;

#[cfg(feature = "client")]
pub mod client;

#[cfg(feature = "server")]
pub mod server;

#[cfg(feature = "tls")]
pub mod tls;

pub use document::{Block, BlockType, Encoding};
pub use request::{Parameter, Range, Request, RequestError, Subprotocol};
pub use response::{Header, ResponseError, RetryAfter, Size};
pub use status::{Major, Status};

pub const DEFAULT_PORT: u16 = 1517;

pub const SCHEME: &str = "scorpion";

pub const SCHEME_TLS: &str = "scorpions";

pub fn is_tls_hello(first_byte: u8) -> bool {
    first_byte == 0x16
}

pub const MAX_REQUEST_LINE: usize = 8192;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_subprotocol_byte_can_be_mistaken_for_a_tls_hello() {
        for subprotocol in [
            Subprotocol::Receive,
            Subprotocol::Send,
            Subprotocol::Interactive,
            Subprotocol::Meta,
        ] {
            assert!(
                !is_tls_hello(subprotocol.byte()),
                "{subprotocol} would be read as a TLS record"
            );
        }
        assert!(is_tls_hello(0x16));
    }
}
