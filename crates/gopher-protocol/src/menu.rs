#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GopherKind {
    Info,
    Error,
    Text,
    Submenu,
    Search,
    Binary,
    Image,
    Sound,
    Telnet,
    Cso,
    Url,
    Other(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GopherPlus {
    Supported,
    Form,
}

impl GopherPlus {
    fn from_field(field: &str) -> Option<Self> {
        match field.trim() {
            "+" => Some(Self::Supported),
            "?" => Some(Self::Form),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GopherItem {
    pub kind: GopherKind,
    pub raw_type: char,
    pub display: String,
    pub url: Option<String>,
    pub plus: Option<GopherPlus>,
}

pub fn parse(body: &str) -> Vec<GopherItem> {
    let mut items = Vec::new();
    for line in body.lines() {
        if line == "." {
            break;
        }
        if line.is_empty() {
            continue;
        }
        if let Some(item) = parse_line(line) {
            items.push(item);
        }
    }
    items
}

fn parse_line(line: &str) -> Option<GopherItem> {
    let mut chars = line.chars();
    let type_char = chars.next()?;
    let rest = chars.as_str();

    let mut parts = rest.splitn(5, '\t');
    let display = parts.next()?.to_string();
    let selector = parts.next().unwrap_or("");
    let host = parts.next().unwrap_or("");
    let port = parts.next().unwrap_or("70");
    let plus = parts.next().and_then(GopherPlus::from_field);

    match type_char {
        'i' => Some(GopherItem {
            kind: GopherKind::Info,
            raw_type: type_char,
            display,
            url: None,
            plus,
        }),
        '3' => Some(GopherItem {
            kind: GopherKind::Error,
            raw_type: type_char,
            display,
            url: None,
            plus,
        }),
        'h' => {
            let url = selector.strip_prefix("URL:").unwrap_or(selector).trim();
            if url.is_empty() {
                return None;
            }
            Some(GopherItem {
                kind: GopherKind::Url,
                raw_type: type_char,
                display,
                url: Some(url.to_string()),
                plus,
            })
        }
        _ => {
            if host.is_empty() {
                return None;
            }
            let url = synthesise_gopher_url(type_char, host, port, selector);
            Some(GopherItem {
                kind: kind_of(type_char),
                raw_type: type_char,
                display,
                url: Some(url),
                plus,
            })
        }
    }
}

fn kind_of(type_char: char) -> GopherKind {
    match type_char {
        '0' => GopherKind::Text,
        '1' => GopherKind::Submenu,
        '2' => GopherKind::Cso,
        '7' => GopherKind::Search,
        '9' => GopherKind::Binary,
        'g' | 'I' => GopherKind::Image,
        's' => GopherKind::Sound,
        '8' | 'T' => GopherKind::Telnet,
        other => GopherKind::Other(other),
    }
}

fn synthesise_gopher_url(type_char: char, host: &str, port: &str, selector: &str) -> String {
    let port_part = if port.is_empty() || port == "70" {
        String::new()
    } else {
        format!(":{port}")
    };
    let mut url = format!("gopher://{host}{port_part}/{type_char}");
    for char in selector.chars() {
        match char {
            '%' => url.push_str("%25"),
            '?' => url.push_str("%3F"),
            '#' => url.push_str("%23"),
            char => url.push(char),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: char, display: &str, selector: &str, host: &str, port: &str) -> String {
        format!("{t}{display}\t{selector}\t{host}\t{port}\r\n")
    }

    #[test]
    fn standard_item_synthesises_url_with_type_and_selector() {
        let items = parse(&line(
            '0',
            "Welcome text",
            "/welcome.txt",
            "example.test",
            "70",
        ));
        assert_eq!(
            items,
            vec![GopherItem {
                kind: GopherKind::Text,
                raw_type: '0',
                display: "Welcome text".into(),
                url: Some("gopher://example.test/0/welcome.txt".into()),
                plus: None,
            }]
        );
    }

    #[test]
    fn non_default_port_appears_in_url() {
        let items = parse(&line('1', "Sub", "/sub", "example.test", "7070"));
        assert_eq!(
            items[0].url.as_deref(),
            Some("gopher://example.test:7070/1/sub")
        );
        assert_eq!(items[0].kind, GopherKind::Submenu);
    }

    #[test]
    fn a_selector_keeps_the_marks_a_url_would_read_as_its_own() {
        let items = parse(&line('0', "Odd", "/50%?a#b", "example.test", "70"));
        assert_eq!(
            items[0].url.as_deref(),
            Some("gopher://example.test/0/50%25%3Fa%23b")
        );
    }

    #[test]
    fn url_item_extracts_target() {
        let items = parse(&line(
            'h',
            "External",
            "URL:https://example.test/",
            ".",
            "70",
        ));
        assert_eq!(items[0].kind, GopherKind::Url);
        assert_eq!(items[0].url.as_deref(), Some("https://example.test/"));
    }

    #[test]
    fn info_and_error_carry_no_url() {
        let items = parse(&format!(
            "{}{}",
            line('i', "hello", "", "example.test", "70"),
            line('3', "boom", "", "example.test", "70"),
        ));
        assert_eq!(
            items[0],
            GopherItem {
                kind: GopherKind::Info,
                raw_type: 'i',
                display: "hello".into(),
                url: None,
                plus: None
            }
        );
        assert_eq!(
            items[1],
            GopherItem {
                kind: GopherKind::Error,
                raw_type: '3',
                display: "boom".into(),
                url: None,
                plus: None
            }
        );
    }

    #[test]
    fn telnet_and_tn3270_are_both_telnet_and_keep_their_type() {
        let items = parse(&format!(
            "{}{}",
            line('8', "telnet", "", "example.test", "23"),
            line('T', "tn3270", "", "example.test", "23"),
        ));
        let got: Vec<_> = items
            .iter()
            .map(|item| (item.kind.clone(), item.raw_type))
            .collect();
        assert_eq!(
            got,
            [(GopherKind::Telnet, '8'), (GopherKind::Telnet, 'T')],
            "RFC 1436: 8 is telnet, T is tn3270"
        );
    }

    #[test]
    fn cso_is_named_and_folded_types_keep_their_character() {
        let items = parse(&format!(
            "{}{}{}",
            line('2', "phone book", "", "example.test", "105"),
            line('g', "a gif", "/a.gif", "example.test", "70"),
            line('5', "dos binary", "/a.exe", "example.test", "70"),
        ));
        assert_eq!(items[0].kind, GopherKind::Cso);
        assert_eq!(items[0].url.as_deref(), Some("gopher://example.test:105/2"));
        assert_eq!(
            (items[1].kind.clone(), items[1].raw_type),
            (GopherKind::Image, 'g')
        );
        assert_eq!(
            (items[2].kind.clone(), items[2].raw_type),
            (GopherKind::Other('5'), '5')
        );
    }

    #[test]
    fn period_terminator_stops_parsing() {
        let items = parse(&format!(
            "{}{}{}",
            line('i', "before", "", "example.test", "70"),
            ".\r\n",
            line('1', "after", "/x", "example.test", "70"),
        ));
        assert_eq!(items.len(), 1);
    }

    #[test]
    fn resource_with_missing_host_is_skipped() {
        assert!(parse("1Bad item\t/sel\t\t70\r\n").is_empty());
    }

    #[test]
    fn a_gopher_plus_marker_is_read_from_the_fifth_field() {
        let items = parse("1Archive\t/arc\texample.test\t70\t+\r\n");
        assert_eq!(items[0].plus, Some(GopherPlus::Supported));

        let items = parse("7Search\t/find\texample.test\t70\t?\r\n");
        assert_eq!(items[0].plus, Some(GopherPlus::Form));
        assert_eq!(items[0].kind, GopherKind::Search);
    }

    #[test]
    fn a_plus_field_does_not_leak_into_the_port() {
        let items = parse("1Archive\t/arc\texample.test\t70\t+\r\n");
        assert_eq!(items[0].url.as_deref(), Some("gopher://example.test/1/arc"));

        let items = parse("1Archive\t/arc\texample.test\t7070\t+\r\n");
        assert_eq!(
            items[0].url.as_deref(),
            Some("gopher://example.test:7070/1/arc")
        );
    }

    #[test]
    fn an_unrecognised_fifth_field_is_not_a_marker() {
        let items = parse("1Thing\t/t\texample.test\t70\tsomething else\r\n");
        assert_eq!(items[0].plus, None);
        assert_eq!(items[0].url.as_deref(), Some("gopher://example.test/1/t"));
    }

    #[test]
    fn a_plain_rfc1436_menu_has_no_markers() {
        let items = parse(&line('0', "Plain", "/p", "example.test", "70"));
        assert_eq!(items[0].plus, None);
    }

    #[test]
    fn unknown_type_stays_navigable() {
        let items = parse(&line('X', "weird", "/sel", "example.test", "70"));
        assert_eq!(items[0].kind, GopherKind::Other('X'));
        assert_eq!(items[0].url.as_deref(), Some("gopher://example.test/X/sel"));
    }
}
