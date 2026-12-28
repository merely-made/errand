#![cfg_attr(all(doctest, feature = "gemini"), doc = include_str!("../tests/doctests.md"))]
pub mod parse;
#[cfg(feature = "serve")]
pub mod serve;
#[cfg(feature = "gemini")]
mod transport;

#[cfg(feature = "gemini")]
pub use transport::*;
