use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subprotocol {
    Receive,
    Send,
    Interactive,
    Meta,
}

impl Subprotocol {
    pub fn byte(self) -> u8 {
        match self {
            Self::Receive => b'R',
            Self::Send => b'S',
            Self::Interactive => b'I',
            Self::Meta => b'M',
        }
    }

    pub fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            b'R' => Self::Receive,
            b'S' => Self::Send,
            b'I' => Self::Interactive,
            b'M' => Self::Meta,
            _ => return None,
        })
    }
}

impl fmt::Display for Subprotocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Receive => "R",
            Self::Send => "S",
            Self::Interactive => "I",
            Self::Meta => "M",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: u64,
    pub end: Option<u64>,
}

impl Range {
    pub fn new(start: u64, end: u64) -> Self {
        Self {
            start,
            end: Some(end),
        }
    }

    pub fn from(start: u64) -> Self {
        Self { start, end: None }
    }

    pub fn len(self) -> Option<u64> {
        self.end.map(|end| end.saturating_sub(self.start))
    }

    pub fn is_empty(self) -> bool {
        self.len() == Some(0)
    }

    fn parse(text: &str) -> Option<Self> {
        let (start, end) = text.split_once('-')?;
        let start = start.parse().ok()?;
        let end = if end.is_empty() {
            None
        } else {
            Some(end.parse().ok()?)
        };
        Some(Self { start, end })
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.end {
            Some(end) => write!(f, "{}-{end}", self.start),
            None => write!(f, "{}-", self.start),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Parameter {
    #[default]
    None,
    Range(Range),
    Version(String),
    Hmac {
        hmac: String,
        version: String,
    },
    Capabilities(String),
    DesiredType(String),
}

impl Parameter {
    pub fn render(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Range(range) => range.to_string(),
            Self::Version(version) => version.clone(),
            Self::Hmac { hmac, version } => format!("{hmac}@{version}"),
            Self::Capabilities(codes) => codes.clone(),
            Self::DesiredType(kind) => kind.clone(),
        }
    }

    pub fn parse(subprotocol: Subprotocol, text: &str) -> Result<Self, RequestError> {
        if text.is_empty() {
            return Ok(Self::None);
        }
        Ok(match subprotocol {
            Subprotocol::Receive => {
                Self::Range(Range::parse(text).ok_or(RequestError::MalformedRange)?)
            }
            Subprotocol::Send => match text.split_once('@') {
                Some((hmac, version)) => Self::Hmac {
                    hmac: hmac.to_string(),
                    version: version.to_string(),
                },
                None => Self::Version(text.to_string()),
            },
            Subprotocol::Interactive => Self::Capabilities(text.to_string()),
            Subprotocol::Meta => Self::DesiredType(text.to_string()),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestError {
    Malformed,
    UnknownSubprotocol,
    MalformedRange,
    RelativeUrl,
    TooLong,
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "request line is malformed",
            Self::UnknownSubprotocol => "first byte is not a known subprotocol",
            Self::MalformedRange => "range parameter is malformed",
            Self::RelativeUrl => "request URL has no scheme, and the scheme is mandatory",
            Self::TooLong => "request line exceeds the permitted length",
        })
    }
}

impl core::error::Error for RequestError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub subprotocol: Subprotocol,
    pub parameter: Parameter,
    pub url: String,
}

impl Request {
    pub fn receive(url: impl Into<String>) -> Self {
        Self {
            subprotocol: Subprotocol::Receive,
            parameter: Parameter::None,
            url: url.into(),
        }
    }

    pub fn receive_range(url: impl Into<String>, range: Range) -> Self {
        Self {
            subprotocol: Subprotocol::Receive,
            parameter: Parameter::Range(range),
            url: url.into(),
        }
    }

    pub fn meta(url: impl Into<String>) -> Self {
        Self {
            subprotocol: Subprotocol::Meta,
            parameter: Parameter::None,
            url: url.into(),
        }
    }

    pub fn send(url: impl Into<String>, version: Option<String>) -> Self {
        Self {
            subprotocol: Subprotocol::Send,
            parameter: version.map_or(Parameter::None, Parameter::Version),
            url: url.into(),
        }
    }

    pub fn interactive(url: impl Into<String>, capabilities: Option<String>) -> Self {
        Self {
            subprotocol: Subprotocol::Interactive,
            parameter: capabilities.map_or(Parameter::None, Parameter::Capabilities),
            url: url.into(),
        }
    }

    pub fn to_wire(&self) -> Vec<u8> {
        let url = strip_fragment(&self.url);
        let mut line = Vec::with_capacity(url.len() + 8);
        line.push(self.subprotocol.byte());
        line.extend_from_slice(self.parameter.render().as_bytes());
        line.push(b' ');
        line.extend_from_slice(url.as_bytes());
        line.extend_from_slice(b"\r\n");
        line
    }

    pub fn parse(line: &str) -> Result<Self, RequestError> {
        let line = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);

        let mut bytes = line.chars();
        let first = bytes.next().ok_or(RequestError::Malformed)?;
        let subprotocol = u8::try_from(first)
            .ok()
            .and_then(Subprotocol::from_byte)
            .ok_or(RequestError::UnknownSubprotocol)?;

        let rest = &line[first.len_utf8()..];
        let (parameter, url) = rest.split_once(' ').ok_or(RequestError::Malformed)?;
        if url.is_empty() {
            return Err(RequestError::Malformed);
        }
        if !has_scheme(url) {
            return Err(RequestError::RelativeUrl);
        }

        Ok(Self {
            subprotocol,
            parameter: Parameter::parse(subprotocol, parameter)?,
            url: url.to_string(),
        })
    }
}

fn has_scheme(url: &str) -> bool {
    let Some(colon) = url.find(':') else {
        return false;
    };
    let scheme = &url[..colon];
    let mut chars = scheme.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn strip_fragment(url: &str) -> &str {
    url.split_once('#').map_or(url, |(head, _)| head)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_receive_round_trips() {
        let request = Request::receive("scorpion://example.com/");
        assert_eq!(request.to_wire(), b"R scorpion://example.com/\r\n");
        assert_eq!(
            Request::parse("R scorpion://example.com/\r\n").unwrap(),
            request
        );
    }

    #[test]
    fn a_range_end_is_exclusive() {
        let range = Range::parse("3-9").unwrap();
        assert_eq!(range.start, 3);
        assert_eq!(range.end, Some(9));
        assert_eq!(range.len(), Some(6));
    }

    #[test]
    fn an_open_ended_range_round_trips() {
        let request = Request::receive_range("scorpion://example.com/big", Range::from(4096));
        assert_eq!(request.to_wire(), b"R4096- scorpion://example.com/big\r\n");
        let parsed = Request::parse("R4096- scorpion://example.com/big").unwrap();
        assert_eq!(parsed.parameter, Parameter::Range(Range::from(4096)));
    }

    #[test]
    fn a_send_parameter_splits_hmac_from_version() {
        let parsed = Request::parse("Sabc123@v7 scorpion://example.com/page").unwrap();
        assert_eq!(
            parsed.parameter,
            Parameter::Hmac {
                hmac: "abc123".into(),
                version: "v7".into()
            }
        );
        let empty = Request::parse("Sabc123@ scorpion://example.com/page").unwrap();
        assert_eq!(
            empty.parameter,
            Parameter::Hmac {
                hmac: "abc123".into(),
                version: String::new()
            }
        );
    }

    #[test]
    fn a_send_without_an_at_sign_is_a_bare_version() {
        let parsed = Request::parse("Sv7 scorpion://example.com/page").unwrap();
        assert_eq!(parsed.parameter, Parameter::Version("v7".into()));
    }

    #[test]
    fn the_same_bytes_mean_different_things_per_subprotocol() {
        assert_eq!(
            Parameter::parse(Subprotocol::Receive, "3-9").unwrap(),
            Parameter::Range(Range::new(3, 9))
        );
        assert_eq!(
            Parameter::parse(Subprotocol::Meta, "3-9").unwrap(),
            Parameter::DesiredType("3-9".into())
        );
    }

    #[test]
    fn a_relative_url_is_refused() {
        assert_eq!(
            Request::parse("R /just/a/path"),
            Err(RequestError::RelativeUrl)
        );
        assert_eq!(
            Request::parse("R example.com/path"),
            Err(RequestError::RelativeUrl)
        );
    }

    #[test]
    fn the_fragment_never_reaches_the_server() {
        let request = Request::receive("scorpion://example.com/doc#section-3");
        assert_eq!(request.to_wire(), b"R scorpion://example.com/doc\r\n");
    }

    #[test]
    fn an_unknown_subprotocol_is_named_as_such() {
        assert_eq!(
            Request::parse("G scorpion://example.com/"),
            Err(RequestError::UnknownSubprotocol)
        );
    }

    #[test]
    fn a_malformed_range_is_refused_rather_than_silently_dropped() {
        assert_eq!(
            Request::parse("Rbanana scorpion://example.com/"),
            Err(RequestError::MalformedRange)
        );
    }

    #[test]
    fn interactive_capabilities_are_carried_verbatim() {
        let parsed = Request::parse("IL1x80;24 scorpion://example.com/shell").unwrap();
        assert_eq!(parsed.parameter, Parameter::Capabilities("L1x80;24".into()));
        assert_eq!(
            parsed.to_wire(),
            b"IL1x80;24 scorpion://example.com/shell\r\n"
        );
    }
}
