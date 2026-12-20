use std::path::PathBuf;

pub const MISFIN_PORT: u16 = 1958;

pub const MAX_REQUEST_BYTES: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MisfinAddress {
    pub mailbox: String,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MisfinSender {
    pub address: MisfinAddress,
    pub blurb: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MisfinIdentitySpec {
    pub address: MisfinAddress,
    pub blurb: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MisfinGemmail {
    pub sender: Option<MisfinSender>,
    pub recipients: Vec<MisfinAddress>,
    pub timestamp: Option<String>,
    pub subject: Option<String>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MisfinIdentityStatus {
    pub address: String,
    pub path: Option<PathBuf>,
    pub exists: bool,
    pub blurb: Option<String>,
    pub certificate_fingerprint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MisfinIdentityMaterial {
    pub certificate_der: Vec<u8>,
    pub private_key_pkcs8_der: SecretSlice<u8>,
}

pub use secrecy::{ExposeSecret, SecretSlice};

impl MisfinAddress {
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        let (mailbox, host) = trimmed
            .split_once('@')
            .ok_or_else(|| format!("Invalid Misfin address '{trimmed}'."))?;
        if mailbox.is_empty() || host.is_empty() {
            return Err(format!("Invalid Misfin address '{trimmed}'."));
        }
        Ok(Self {
            mailbox: mailbox.to_string(),
            host: host.to_ascii_lowercase(),
        })
    }

    pub fn from_url(url: &url::Url) -> Result<Self, String> {
        let mailbox = url.username().trim();
        if mailbox.is_empty() {
            return Err(
                "Misfin URL is missing the recipient mailbox in the username position.".to_string(),
            );
        }
        let host = url
            .host_str()
            .ok_or_else(|| "Misfin URL is missing a host.".to_string())?;
        Self::parse(&format!("{mailbox}@{host}"))
    }

    pub fn as_addr_spec(&self) -> String {
        format!("{}@{}", self.mailbox, self.host)
    }
}

pub fn url_string_for_address(address: &MisfinAddress, explicit_port: Option<u16>) -> String {
    if let Some(port) = explicit_port {
        format!("misfin://{}@{}:{port}", address.mailbox, address.host)
    } else {
        format!("misfin://{}@{}", address.mailbox, address.host)
    }
}

pub fn certificate_fingerprint(certificate_der: &[u8]) -> String {
    helpers::sha256_hex(certificate_der)
}

pub fn normalize_fingerprint(input: &str) -> String {
    input
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

pub fn identity_salt(address: &MisfinAddress) -> Vec<u8> {
    [
        b"mere/misfin/identity/v1/".as_slice(),
        address.as_addr_spec().as_bytes(),
    ]
    .concat()
}

mod gemmail;
mod helpers;
mod identity;
mod status;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
mod mailbox;
#[cfg(feature = "server")]
mod server;
#[cfg(feature = "server")]
mod x509_identity;

pub use gemmail::{parse_gemmail, reply_recipients};
pub use identity::{
    deterministic_identity, ensure_identity_with_root, forget_identity_with_root,
    identity_material_with_root, identity_status_with_root, rotate_identity_with_root,
};
pub use status::{MisfinStatus, StatusCategory, parse_response_line};

#[cfg(feature = "test-support")]
pub use identity::identity_with_validity_years;

#[cfg(feature = "client")]
pub use client::{SendError, SendOptions, SendReceipt, send};
#[cfg(feature = "server")]
pub use mailbox::{IdentityCheck, MailboxStore, ReceivedMessage, SenderSeen};
#[cfg(feature = "server")]
pub use server::{
    BoundMisfinServer, MisfinResponse, MisfinServer, MisfinServerConfig, ServedMailbox,
};
#[cfg(feature = "server")]
pub use x509_identity::{CertificateIdentity, claimed_address, parse_certificate_identity};

#[cfg(feature = "server")]
#[derive(Debug)]
pub enum MisfinServerError {
    Storage(String),
    Config(String),
    Io(String),
}

#[cfg(feature = "server")]
impl std::fmt::Display for MisfinServerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Storage(message) => write!(formatter, "misfin mailbox storage error: {message}"),
            Self::Config(message) => write!(formatter, "misfin server config error: {message}"),
            Self::Io(message) => write!(formatter, "misfin server IO error: {message}"),
        }
    }
}

#[cfg(feature = "server")]
impl std::error::Error for MisfinServerError {}

#[cfg(test)]
mod lib_tests {
    use super::*;

    #[test]
    fn fingerprints_normalize_per_spec() {
        assert_eq!(normalize_fingerprint("AB:CD:0f"), "abcd0f");
        assert_eq!(normalize_fingerprint("ab cd-0F"), "abcd0f");
    }

    #[test]
    fn addresses_lowercase_the_host_only() {
        let address = MisfinAddress::parse("Mark@Example.TEST").unwrap();
        assert_eq!(address.mailbox, "Mark");
        assert_eq!(address.host, "example.test");
    }
}
