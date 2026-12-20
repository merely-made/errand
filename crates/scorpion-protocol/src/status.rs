#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Major {
    Interactive,
    Input,
    Success,
    Redirect,
    TemporaryError,
    PermanentError,
    CertificateRequired,
    ReadyToReceive,
    Accepted,
}

impl Major {
    pub fn digit(self) -> u8 {
        match self {
            Self::Interactive => 0,
            Self::Input => 1,
            Self::Success => 2,
            Self::Redirect => 3,
            Self::TemporaryError => 4,
            Self::PermanentError => 5,
            Self::CertificateRequired => 6,
            Self::ReadyToReceive => 7,
            Self::Accepted => 8,
        }
    }

    pub fn from_digit(digit: u8) -> Option<Self> {
        Some(match digit {
            0 => Self::Interactive,
            1 => Self::Input,
            2 => Self::Success,
            3 => Self::Redirect,
            4 => Self::TemporaryError,
            5 => Self::PermanentError,
            6 => Self::CertificateRequired,
            7 => Self::ReadyToReceive,
            8 => Self::Accepted,
            _ => return None,
        })
    }

    pub fn has_body(self) -> bool {
        matches!(self, Self::Success)
    }

    fn leading_parameters(self) -> usize {
        match self {
            Self::Success | Self::Accepted => 2,
            Self::TemporaryError => 1,
            Self::CertificateRequired => 1,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Status(u8);

impl Status {
    pub const INTERACTIVE: Self = Self(0);
    pub const INPUT: Self = Self(10);
    pub const OK: Self = Self(20);
    pub const PARTIAL: Self = Self(21);
    pub const METADATA: Self = Self(22);
    pub const TEMPORARY_REDIRECT: Self = Self(30);
    pub const PERMANENT_REDIRECT: Self = Self(31);
    pub const TEMPORARY_ERROR: Self = Self(40);
    pub const MAINTENANCE: Self = Self(41);
    pub const DYNAMIC_FAILURE: Self = Self(42);
    pub const PROXY_ERROR: Self = Self(43);
    pub const SLOW_DOWN: Self = Self(44);
    pub const LOCKED: Self = Self(45);
    pub const PERMANENT_ERROR: Self = Self(50);
    pub const NOT_FOUND: Self = Self(51);
    pub const GONE: Self = Self(52);
    pub const PROXY_REFUSED: Self = Self(53);
    pub const FORBIDDEN: Self = Self(54);
    pub const CONFLICT: Self = Self(55);
    pub const AUTH_REQUIRED: Self = Self(56);
    pub const BAD_REQUEST: Self = Self(59);
    pub const CERTIFICATE_REQUIRED: Self = Self(60);
    pub const CERTIFICATE_UNAUTHORIZED: Self = Self(61);
    pub const CERTIFICATE_INVALID: Self = Self(62);
    pub const READY_NEW: Self = Self(70);
    pub const READY_REPLACE: Self = Self(71);
    pub const READY_OTHER: Self = Self(72);
    pub const ACCEPTED_NEW: Self = Self(80);
    pub const ACCEPTED_MODIFIED: Self = Self(81);
    pub const ACCEPTED_OTHER: Self = Self(82);

    pub fn new(major: u8, minor: u8) -> Option<Self> {
        if major > 8 || minor > 9 {
            return None;
        }
        Some(Self(major * 10 + minor))
    }

    pub fn code(self) -> u8 {
        self.0
    }

    pub fn major(self) -> Major {
        Major::from_digit(self.0 / 10).expect("a Status can only hold digits 0 to 8")
    }

    pub fn minor(self) -> u8 {
        self.0 % 10
    }

    pub fn has_body(self) -> bool {
        self.major().has_body()
    }

    pub fn to_ascii(self) -> [u8; 2] {
        [b'0' + self.0 / 10, b'0' + self.0 % 10]
    }

    fn leading_parameters(self) -> usize {
        self.major().leading_parameters()
    }
}

impl core::fmt::Display for Status {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:02}", self.0)
    }
}

pub(crate) fn split_parameters(status: Status, rest: &str) -> Vec<&str> {
    let leading = status.leading_parameters();
    if rest.is_empty() {
        return Vec::new();
    }
    let mut parts = Vec::with_capacity(leading + 1);
    let mut remainder = rest;
    for _ in 0..leading {
        match remainder.split_once(' ') {
            Some((head, tail)) => {
                parts.push(head);
                remainder = tail;
            }
            None => break,
        }
    }
    if !remainder.is_empty() {
        parts.push(remainder);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minor_code_this_crate_never_heard_of_still_parses_by_class() {
        let invented = Status::new(5, 7).expect("57 is a well-formed code");
        assert_eq!(invented.major(), Major::PermanentError);
        assert_eq!(invented.code(), 57);
        assert_eq!(invented.minor(), 7);
    }

    #[test]
    fn nine_is_not_a_status_class() {
        assert_eq!(Status::new(9, 0), None, "the spec defines 0x through 8x");
        assert_eq!(Major::from_digit(9), None);
    }

    #[test]
    fn only_success_carries_a_body() {
        assert!(Status::OK.has_body());
        assert!(Status::PARTIAL.has_body());
        assert!(Status::METADATA.has_body());
        assert!(!Status::ACCEPTED_NEW.has_body());
        assert!(!Status::READY_NEW.has_body());
        assert!(!Status::INTERACTIVE.has_body());
    }

    #[test]
    fn the_last_parameter_keeps_its_spaces() {
        assert_eq!(
            split_parameters(Status::OK, "1234 text/plain;charset=utf-8"),
            vec!["1234", "text/plain;charset=utf-8"]
        );
        assert_eq!(
            split_parameters(Status::TEMPORARY_ERROR, "60 come back later please"),
            vec!["60", "come back later please"]
        );
        assert_eq!(
            split_parameters(Status::NOT_FOUND, "no such file here"),
            vec!["no such file here"],
            "a 5x line is one free-text parameter, spaces and all"
        );
    }

    #[test]
    fn an_absent_retry_estimate_is_still_a_parameter() {
        assert_eq!(
            split_parameters(Status::MAINTENANCE, "? back in a while"),
            vec!["?", "back in a while"]
        );
    }

    #[test]
    fn codes_render_as_two_digits() {
        assert_eq!(Status::INTERACTIVE.to_ascii(), *b"00");
        assert_eq!(Status::OK.to_ascii(), *b"20");
        assert_eq!(Status::ACCEPTED_OTHER.to_ascii(), *b"82");
        assert_eq!(Status::INTERACTIVE.to_string(), "00");
    }
}
