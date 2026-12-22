#![cfg_attr(doctest, doc = include_str!("../tests/doctests.md"))]
pub const SPARTAN_PORT: u16 = 300;

#[cfg(feature = "net")]
mod client;
#[cfg(feature = "net")]
mod files;
#[cfg(feature = "net")]
mod server;

#[cfg(feature = "net")]
pub use client::{ClientError, FetchOptions, Response, fetch, submit};
#[cfg(feature = "net")]
pub use files::FileHandler;
#[cfg(feature = "net")]
pub use server::{Handler, Request, ServerConfig, SpartanResponse, serve};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Success,
    Redirect,
    ClientError,
    ServerError,
}

impl Status {
    pub fn code(&self) -> u8 {
        match self {
            Self::Success => 2,
            Self::Redirect => 3,
            Self::ClientError => 4,
            Self::ServerError => 5,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            2 => Some(Self::Success),
            3 => Some(Self::Redirect),
            4 => Some(Self::ClientError),
            5 => Some(Self::ServerError),
            _ => None,
        }
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Success => "success",
            Self::Redirect => "redirect",
            Self::ClientError => "client error",
            Self::ServerError => "server error",
        };
        write!(formatter, "{} ({name})", self.code())
    }
}

pub fn parse_prompt_line(line: &str) -> Option<(&str, Option<&str>)> {
    let rest = line.strip_prefix("=:")?.trim_start();
    if rest.is_empty() {
        return None;
    }
    match rest.split_once(char::is_whitespace) {
        Some((target, label)) => {
            let label = label.trim();
            Some((target, (!label.is_empty()).then_some(label)))
        }
        None => Some((rest, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_round_trip() {
        for code in [2u8, 3, 4, 5] {
            assert_eq!(Status::from_code(code).unwrap().code(), code);
        }
        assert!(Status::from_code(6).is_none());
    }

    #[test]
    fn prompt_lines_parse_with_and_without_labels() {
        assert_eq!(
            parse_prompt_line("=: /guestbook/submit Sign the guestbook"),
            Some(("/guestbook/submit", Some("Sign the guestbook")))
        );
        assert_eq!(parse_prompt_line("=:/upload"), Some(("/upload", None)));
        assert_eq!(parse_prompt_line("=> /link"), None);
        assert_eq!(parse_prompt_line("=:"), None);
    }
}
