#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Input,
    Success,
    Redirect,
    TemporaryFailure,
    PermanentFailure,
    AuthRequired,
    Unchanged,
}

impl Status {
    pub fn from_code(code: u8) -> Option<Self> {
        match code / 10 {
            1 => Some(Self::Input),
            2 => Some(Self::Success),
            3 => Some(Self::Redirect),
            4 => Some(Self::TemporaryFailure),
            5 => Some(Self::PermanentFailure),
            6 => Some(Self::AuthRequired),
            7 => Some(Self::Unchanged),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheInfo {
    pub length: i64,
    pub last_updated: i64,
    pub expires: i64,
}

impl CacheInfo {
    pub fn has_length(&self) -> bool {
        self.length >= 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    Success {
        code: u8,
        cache: CacheInfo,
        mimetype: String,
    },
    Unchanged { code: u8, expires: i64 },
    Meta {
        code: u8,
        status: Status,
        meta: String,
    },
}

impl Header {
    pub fn code(&self) -> u8 {
        match self {
            Self::Success { code, .. } | Self::Unchanged { code, .. } | Self::Meta { code, .. } => {
                *code
            }
        }
    }

    pub fn status(&self) -> Status {
        match self {
            Self::Success { .. } => Status::Success,
            Self::Unchanged { .. } => Status::Unchanged,
            Self::Meta { status, .. } => *status,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MalformedHeader(pub String);

impl std::fmt::Display for MalformedHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "malformed kepler header: {}", self.0)
    }
}

impl std::error::Error for MalformedHeader {}

pub fn request_line(uri: &str, last_cached: i64, language: &str) -> String {
    format!("{uri} {last_cached} {language}\r\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub uri: String,
    pub last_cached: i64,
    pub language: String,
}

pub fn parse_request(line: &str) -> Result<Request, MalformedHeader> {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut fields = line.split(' ');
    let uri = fields
        .next()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| MalformedHeader(line.to_string()))?;
    if uri.len() > MAX_URI {
        return Err(MalformedHeader(format!("URI exceeds {MAX_URI} bytes")));
    }
    let last_cached = fields
        .next()
        .map(|t| {
            t.parse::<i64>()
                .map_err(|_| MalformedHeader(line.to_string()))
        })
        .transpose()?
        .unwrap_or(0);
    let language = fields.next().unwrap_or("").to_string();

    Ok(Request {
        uri: uri.to_string(),
        last_cached,
        language,
    })
}

pub const MAX_URI: usize = 1024;

pub fn parse_header(line: &str) -> Result<Header, MalformedHeader> {
    let line = line.trim_end_matches(['\r', '\n']);
    let bad = || MalformedHeader(line.to_string());

    let bytes = line.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_digit() || !bytes[1].is_ascii_digit() {
        return Err(bad());
    }
    let code = (bytes[0] - b'0') * 10 + (bytes[1] - b'0');
    let status = Status::from_code(code).ok_or_else(bad)?;
    let rest = line.get(2..).unwrap_or("").trim_start();

    match status {
        Status::Success => {
            let mut fields = rest.splitn(4, ' ');
            let mut number = || -> Result<i64, MalformedHeader> {
                fields
                    .next()
                    .ok_or_else(bad)?
                    .parse::<i64>()
                    .map_err(|_| bad())
            };
            let length = number()?;
            let last_updated = number()?;
            let expires = number()?;
            let mimetype = fields.next().ok_or_else(bad)?.trim().to_string();
            if mimetype.is_empty() {
                return Err(bad());
            }
            Ok(Header::Success {
                code,
                cache: CacheInfo {
                    length,
                    last_updated,
                    expires,
                },
                mimetype,
            })
        }
        Status::Unchanged => {
            let expires = rest.split(' ').next().ok_or_else(bad)?;
            Ok(Header::Unchanged {
                code,
                expires: expires.parse::<i64>().map_err(|_| bad())?,
            })
        }
        _ => Ok(Header::Meta {
            code,
            status,
            meta: rest.to_string(),
        }),
    }
}

pub fn format_header(header: &Header) -> String {
    match header {
        Header::Success {
            code,
            cache,
            mimetype,
        } => format!(
            "{code} {} {} {} {mimetype}\r\n",
            cache.length, cache.last_updated, cache.expires
        ),
        Header::Unchanged { code, expires } => format!("{code} {expires}\r\n"),
        Header::Meta { code, meta, .. } => {
            if meta.is_empty() {
                format!("{code}\r\n")
            } else {
                format!("{code} {meta}\r\n")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_specifications_own_success_example_parses() {
        let header = parse_header("20 1548 1777745482 1777759482 text/markdown").unwrap();
        assert_eq!(
            header,
            Header::Success {
                code: 20,
                cache: CacheInfo {
                    length: 1548,
                    last_updated: 1_777_745_482,
                    expires: 1_777_759_482,
                },
                mimetype: "text/markdown".into(),
            }
        );
    }

    #[test]
    fn minus_one_is_unknown_and_survives_the_round_trip() {
        let header = parse_header("20 -1 -1 -1 text/gemini").unwrap();
        let Header::Success { cache, .. } = &header else {
            panic!("expected success");
        };
        assert!(!cache.has_length(), "-1 length means read to end of stream");
        assert_eq!(format_header(&header), "20 -1 -1 -1 text/gemini\r\n");
    }

    #[test]
    fn a_mimetype_keeps_its_parameters() {
        let header = parse_header("20 5 -1 -1 text/gemini; charset=utf-8").unwrap();
        let Header::Success { mimetype, .. } = header else {
            panic!("expected success");
        };
        assert_eq!(mimetype, "text/gemini; charset=utf-8");
    }

    #[test]
    fn the_cache_hit_class_carries_only_an_expiry() {
        let header = parse_header("70 1777759482").unwrap();
        assert_eq!(
            header,
            Header::Unchanged {
                code: 70,
                expires: 1_777_759_482
            }
        );
        assert_eq!(header.status(), Status::Unchanged);
    }

    #[test]
    fn every_other_class_is_a_code_and_a_message() {
        for (line, code, status) in [
            ("10 Your name?", 10, Status::Input),
            ("31 kepler://example.net/moved", 31, Status::Redirect),
            ("44 slow down", 44, Status::TemporaryFailure),
            ("51 not found", 51, Status::PermanentFailure),
            ("61 certificate required", 61, Status::AuthRequired),
        ] {
            let header = parse_header(line).unwrap();
            assert_eq!(header.code(), code);
            assert_eq!(header.status(), status);
        }
    }

    #[test]
    fn a_message_is_optional() {
        let header = parse_header("44").unwrap();
        assert_eq!(header.code(), 44);
        assert_eq!(format_header(&header), "44\r\n");
    }

    #[test]
    fn codes_outside_ten_to_seventy_nine_are_refused() {
        assert!(parse_header("09 nope").is_err());
        assert!(parse_header("80 nope").is_err());
        assert!(parse_header("99 nope").is_err());
    }

    #[test]
    fn a_success_missing_its_metadata_is_refused() {
        assert!(parse_header("20 text/gemini").is_err());
        assert!(parse_header("20 1548 1777745482 text/gemini").is_err());
        assert!(parse_header("20 1548 1777745482 1777759482").is_err());
    }

    #[test]
    fn a_non_numeric_status_is_refused() {
        assert!(parse_header("xx nope").is_err());
        assert!(parse_header("").is_err());
    }

    #[test]
    fn the_request_line_matches_the_specifications_example() {
        assert_eq!(
            request_line("keplers://example.net/index.md", 0, "en"),
            "keplers://example.net/index.md 0 en\r\n"
        );
    }

    #[test]
    fn what_the_client_writes_the_server_reads_back() {
        let line = request_line("kepler://example.net/a", 1_777_745_482, "en-GB");
        assert_eq!(
            parse_request(&line).unwrap(),
            Request {
                uri: "kepler://example.net/a".into(),
                last_cached: 1_777_745_482,
                language: "en-GB".into(),
            }
        );
    }

    #[test]
    fn a_bare_uri_is_still_a_request() {
        let request = parse_request("kepler://example.net/a\r\n").unwrap();
        assert_eq!(request.last_cached, 0);
        assert_eq!(request.language, "");
    }

    #[test]
    fn an_over_long_request_is_refused_at_the_specifications_cap() {
        let long = format!("kepler://example.net/{}", "x".repeat(MAX_URI));
        assert!(parse_request(&long).is_err());
    }

    #[test]
    fn uri_ceiling_excludes_cache_language_and_crlf() {
        let uri = format!("kepler://x/{}", "x".repeat(MAX_URI - "kepler://x/".len()));
        let line = request_line(&uri, i64::MIN, "en-GB,en;q=0.8");
        assert!(line.len() > MAX_URI);
        assert_eq!(parse_request(&line).unwrap().uri.len(), MAX_URI);
        assert!(parse_request(&request_line(&(uri + "x"), 0, "en")).is_err());
    }

    #[test]
    fn headers_round_trip_through_both_directions() {
        for line in [
            "20 1548 1777745482 1777759482 text/markdown",
            "70 1777759482",
            "31 kepler://example.net/moved",
            "51 not found",
        ] {
            let header = parse_header(line).unwrap();
            let rendered = format_header(&header);
            assert_eq!(rendered, format!("{line}\r\n"));
            assert_eq!(parse_header(&rendered).unwrap(), header);
        }
    }
}
