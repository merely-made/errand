use core::fmt;

use crate::status::{Status, split_parameters};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Known(u64),
    Unknown,
}

impl Size {
    pub fn known(self) -> Option<u64> {
        match self {
            Self::Known(size) => Some(size),
            Self::Unknown => None,
        }
    }

    fn parse(text: &str) -> Option<Self> {
        if text == "?" {
            return Some(Self::Unknown);
        }
        text.parse().ok().map(Self::Known)
    }
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known(size) => write!(f, "{size}"),
            Self::Unknown => f.write_str("?"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryAfter {
    Seconds(u32),
    Unknown,
}

impl RetryAfter {
    pub fn seconds(self) -> Option<u32> {
        match self {
            Self::Seconds(seconds) => Some(seconds),
            Self::Unknown => None,
        }
    }

    fn parse(text: &str) -> Option<Self> {
        if text == "?" {
            return Some(Self::Unknown);
        }
        let seconds: u32 = text.parse().ok()?;
        (seconds < (1 << 31)).then_some(Self::Seconds(seconds))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificateScope {
    pub match_kind: ScopeMatch,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeMatch {
    Exact,
    AnyQuery,
    Prefix,
    Unspecified,
}

impl ScopeMatch {
    fn from_char(c: char) -> Option<Self> {
        Some(match c {
            '=' => Self::Exact,
            '+' => Self::AnyQuery,
            '*' => Self::Prefix,
            '-' => Self::Unspecified,
            _ => return None,
        })
    }
}

impl CertificateScope {
    fn parse(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        let match_kind = ScopeMatch::from_char(chars.next()?)?;
        Some(Self {
            match_kind,
            url: chars.as_str().to_string(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseError {
    Malformed,
    UnknownStatusClass,
    MissingParameters,
    MalformedSize,
    TooLong,
}

impl fmt::Display for ResponseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "status line is malformed",
            Self::UnknownStatusClass => "status class 9 is not defined",
            Self::MissingParameters => "a success response must declare a size and a type",
            Self::MalformedSize => "declared size is neither a number nor '?'",
            Self::TooLong => "status line exceeds the permitted length",
        })
    }
}

impl core::error::Error for ResponseError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub status: Status,
    pub parameters: Vec<String>,
}

impl Header {
    pub fn parse(line: &str) -> Result<Self, ResponseError> {
        let line = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);

        let digits = line.as_bytes();
        if digits.len() < 2 || !digits[0].is_ascii_digit() || !digits[1].is_ascii_digit() {
            return Err(ResponseError::Malformed);
        }
        let status = Status::new(digits[0] - b'0', digits[1] - b'0')
            .ok_or(ResponseError::UnknownStatusClass)?;

        let rest = match line.get(2..) {
            None | Some("") => "",
            Some(rest) => rest.strip_prefix(' ').ok_or(ResponseError::Malformed)?,
        };

        Ok(Self {
            status,
            parameters: split_parameters(status, rest)
                .into_iter()
                .map(str::to_string)
                .collect(),
        })
    }

    pub fn to_wire(&self) -> Vec<u8> {
        let mut line = Vec::new();
        line.extend_from_slice(&self.status.to_ascii());
        for parameter in &self.parameters {
            line.push(b' ');
            line.extend_from_slice(parameter.as_bytes());
        }
        line.extend_from_slice(b"\r\n");
        line
    }

    pub fn success(&self) -> Option<Result<Success<'_>, ResponseError>> {
        use crate::status::Major;
        if !matches!(self.status.major(), Major::Success | Major::Accepted) {
            return None;
        }
        if self.parameters.is_empty() && self.status.major() == Major::Accepted {
            return Some(Ok(Success {
                size: Size::Unknown,
                media_type: "",
                version: None,
            }));
        }
        if self.parameters.len() < 2 {
            return Some(Err(ResponseError::MissingParameters));
        }
        let Some(size) = Size::parse(&self.parameters[0]) else {
            return Some(Err(ResponseError::MalformedSize));
        };
        Some(Ok(Success {
            size,
            media_type: &self.parameters[1],
            version: self.parameters.get(2).map(String::as_str),
        }))
    }

    pub fn redirect(&self) -> Option<&str> {
        (self.status.major() == crate::status::Major::Redirect)
            .then(|| self.parameters.first().map(String::as_str))
            .flatten()
    }

    pub fn prompt(&self) -> Option<&str> {
        (self.status.major() == crate::status::Major::Input)
            .then(|| self.parameters.first().map(String::as_str))
            .flatten()
    }

    pub fn temporary_error(&self) -> Option<(RetryAfter, Option<&str>)> {
        if self.status.major() != crate::status::Major::TemporaryError {
            return None;
        }
        let retry = self
            .parameters
            .first()
            .and_then(|text| RetryAfter::parse(text))
            .unwrap_or(RetryAfter::Unknown);
        Some((retry, self.parameters.get(1).map(String::as_str)))
    }

    pub fn certificate_request(&self) -> Option<(Option<CertificateScope>, Option<&str>)> {
        if self.status.major() != crate::status::Major::CertificateRequired {
            return None;
        }
        Some((
            self.parameters
                .first()
                .and_then(|t| CertificateScope::parse(t)),
            self.parameters.get(1).map(String::as_str),
        ))
    }

    pub fn message(&self) -> Option<&str> {
        use crate::status::Major;
        match self.status.major() {
            Major::PermanentError => self.parameters.first().map(String::as_str),
            Major::TemporaryError => self.parameters.get(1).map(String::as_str),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Success<'a> {
    pub size: Size,
    pub media_type: &'a str,
    pub version: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_success_line_parses_size_type_and_version() {
        let header = Header::parse("20 1234 text/plain;charset=utf-8 v7\r\n").unwrap();
        assert_eq!(header.status, Status::OK);
        let success = header.success().unwrap().unwrap();
        assert_eq!(success.size, Size::Known(1234));
        assert_eq!(success.media_type, "text/plain;charset=utf-8");
        assert_eq!(success.version, Some("v7"));
    }

    #[test]
    fn a_dynamic_file_may_decline_to_state_its_size() {
        let header = Header::parse("20 ? text/scorpion").unwrap();
        let success = header.success().unwrap().unwrap();
        assert_eq!(success.size, Size::Unknown);
        assert_eq!(success.size.known(), None);
    }

    #[test]
    fn a_partial_response_reports_the_whole_file_size() {
        let header = Header::parse("21 100000 application/octet-stream").unwrap();
        assert_eq!(header.status, Status::PARTIAL);
        assert_eq!(header.success().unwrap().unwrap().size, Size::Known(100000));
    }

    #[test]
    fn a_deleted_file_accepts_with_no_parameters_at_all() {
        let header = Header::parse("81").unwrap();
        assert_eq!(header.parameters, Vec::<String>::new());
        assert!(header.success().unwrap().is_ok());
    }

    #[test]
    fn typed_accessors_refuse_to_read_the_wrong_class() {
        let header = Header::parse("44 30 slow down").unwrap();
        assert!(header.success().is_none());
        assert!(header.redirect().is_none());
        let (retry, message) = header.temporary_error().unwrap();
        assert_eq!(retry, RetryAfter::Seconds(30));
        assert_eq!(message, Some("slow down"));
    }

    #[test]
    fn a_retry_estimate_beyond_31_bits_is_out_of_spec() {
        let header = Header::parse("40 4294967295 too big").unwrap();
        let (retry, _) = header.temporary_error().unwrap();
        assert_eq!(
            retry,
            RetryAfter::Unknown,
            "a value the spec forbids degrades to 'no estimate', not to a wrong one"
        );
    }

    #[test]
    fn a_certificate_scope_splits_its_match_character() {
        let header = Header::parse("60 */private/ a member certificate is needed").unwrap();
        let (scope, explanation) = header.certificate_request().unwrap();
        let scope = scope.unwrap();
        assert_eq!(scope.match_kind, ScopeMatch::Prefix);
        assert_eq!(scope.url, "/private/");
        assert_eq!(explanation, Some("a member certificate is needed"));
    }

    #[test]
    fn an_empty_scope_url_means_the_current_url() {
        let header = Header::parse("60 = this exact page only").unwrap();
        let (scope, _) = header.certificate_request().unwrap();
        let scope = scope.unwrap();
        assert_eq!(scope.match_kind, ScopeMatch::Exact);
        assert_eq!(scope.url, "", "empty means the current URL");
    }

    #[test]
    fn a_redirect_carries_its_target() {
        let header = Header::parse("31 scorpion://example.com/moved").unwrap();
        assert_eq!(header.redirect(), Some("scorpion://example.com/moved"));
    }

    #[test]
    fn an_error_message_keeps_its_spaces() {
        let header = Header::parse("51 no such file, maybe it is at Area 51").unwrap();
        assert_eq!(
            header.message(),
            Some("no such file, maybe it is at Area 51")
        );
    }

    #[test]
    fn headers_round_trip() {
        for line in [
            "20 1234 text/plain",
            "31 scorpion://example.com/moved",
            "44 30 slow down",
            "60 */private/ certificate needed",
            "00",
        ] {
            let header = Header::parse(line).unwrap();
            let rendered = header.to_wire();
            assert_eq!(
                String::from_utf8(rendered).unwrap(),
                format!("{line}\r\n"),
                "round trip of {line:?}"
            );
        }
    }

    #[test]
    fn class_nine_is_refused() {
        assert_eq!(
            Header::parse("90 whatever"),
            Err(ResponseError::UnknownStatusClass)
        );
    }
}
