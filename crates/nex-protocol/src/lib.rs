#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
pub const NEX_PORT: u16 = 1900;

mod client;
mod listing;
mod server;

pub use client::{ClientError, FetchOptions, fetch, fetch_path};
pub use listing::{ListingLine, parse_listing};
pub use server::{FileHandler, Handler, Request, ServerConfig, serve};

pub fn is_directory_path(path: &str) -> bool {
    path.is_empty() || path.ends_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_paths_per_spec() {
        assert!(is_directory_path(""));
        assert!(is_directory_path("/"));
        assert!(is_directory_path("/nexlog/"));
        assert!(!is_directory_path("/about.txt"));
    }
}
