#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScrollLine {
    Heading { level: u8, text: String },
    Text(String),
    Blank,
    Quote { depth: u8, text: String },
    ListItem {
        depth: u8,
        ordinal: Option<String>,
        text: String,
    },
    Link {
        url: String,
        label: String,
        relation: Option<Relation>,
    },
    InputLink { url: String, prompt: String },
    ThematicBreak,
    CodeBlock {
        tag: Option<String>,
        lines: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub polarity: Polarity,
    pub tag: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polarity {
    Positive,
    Neutral,
    Negative,
}

pub fn parse(text: &str) -> Vec<ScrollLine> {
    let mut lines = Vec::new();
    let mut code: Option<(Option<String>, Vec<String>)> = None;

    for raw in text.lines() {
        if let Some((tag, collected)) = &mut code {
            if raw.starts_with("```") {
                lines.push(ScrollLine::CodeBlock {
                    tag: tag.take(),
                    lines: std::mem::take(collected),
                });
                code = None;
            } else {
                collected.push(raw.to_string());
            }
            continue;
        }

        if let Some(rest) = raw.strip_prefix("```") {
            let tag = rest.trim();
            code = Some(((!tag.is_empty()).then(|| tag.to_string()), Vec::new()));
            continue;
        }

        lines.push(parse_line(raw));
    }

    if let Some((tag, collected)) = code {
        lines.push(ScrollLine::CodeBlock {
            tag,
            lines: collected,
        });
    }
    lines
}

fn parse_line(raw: &str) -> ScrollLine {
    if raw.trim().is_empty() {
        return ScrollLine::Blank;
    }

    if let Some(rest) = raw.strip_prefix('\\') {
        if is_escapable(rest) {
            return ScrollLine::Text(rest.to_string());
        }
        return ScrollLine::Text(raw.to_string());
    }

    if raw == "---" {
        return ScrollLine::ThematicBreak;
    }

    if raw.starts_with('#') {
        let level = raw.chars().take_while(|c| *c == '#').count();
        if level <= 5 {
            return ScrollLine::Heading {
                level: level as u8,
                text: raw[level..].trim_start().to_string(),
            };
        }
        return ScrollLine::Text(raw.to_string());
    }

    if raw.starts_with('>') {
        let depth = raw.chars().take_while(|c| *c == '>').count();
        return ScrollLine::Quote {
            depth: depth.min(255) as u8,
            text: raw[depth..].trim_start().to_string(),
        };
    }

    if let Some(rest) = raw.strip_prefix("=>") {
        let (url, label) = split_link(rest);
        let (label, relation) = split_relation(&label);
        return ScrollLine::Link {
            url,
            label,
            relation,
        };
    }

    if let Some(rest) = raw.strip_prefix("=:") {
        let (url, prompt) = split_link(rest);
        return ScrollLine::InputLink { url, prompt };
    }

    let stars = raw.chars().take_while(|c| *c == '*').count();
    if (1..=4).contains(&stars) {
        let after = &raw[stars..];
        if let Some(text) = after.strip_prefix([' ', '\t']) {
            let (ordinal, text) = split_ordinal(text);
            return ScrollLine::ListItem {
                depth: stars as u8,
                ordinal,
                text,
            };
        }
    }

    ScrollLine::Text(raw.to_string())
}

fn is_escapable(rest: &str) -> bool {
    let stars = rest.chars().take_while(|c| *c == '*').count();
    if (1..=4).contains(&stars) {
        return true;
    }
    let hashes = rest.chars().take_while(|c| *c == '#').count();
    if (1..=5).contains(&hashes) {
        return true;
    }
    rest.starts_with('>')
        || rest.starts_with("=>")
        || rest.starts_with("=:")
        || rest.starts_with("```")
        || rest == "---"
}

fn split_link(rest: &str) -> (String, String) {
    let rest = rest.trim_start();
    match rest.split_once(|c: char| c.is_whitespace()) {
        Some((url, label)) => (url.to_string(), label.trim().to_string()),
        None => (rest.to_string(), String::new()),
    }
}

fn split_relation(label: &str) -> (String, Option<Relation>) {
    let trimmed = label.trim_end();
    let Some(open) = trimmed.rfind('[') else {
        return (label.to_string(), None);
    };
    let Some(inner) = trimmed[open..]
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    else {
        return (label.to_string(), None);
    };
    let (polarity, tag) = match inner.strip_prefix('+') {
        Some(tag) => (Polarity::Positive, tag),
        None => match inner.strip_prefix('-') {
            Some(tag) => (Polarity::Negative, tag),
            None => (Polarity::Neutral, inner),
        },
    };
    if tag.is_empty() && polarity == Polarity::Neutral {
        return (label.to_string(), None);
    }
    (
        trimmed[..open].trim_end().to_string(),
        Some(Relation {
            polarity,
            tag: (!tag.is_empty()).then(|| tag.to_string()),
        }),
    )
}

fn split_ordinal(text: &str) -> (Option<String>, String) {
    let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
    let marker_len = if digits > 0 {
        digits
    } else if text.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        1
    } else {
        0
    };
    if marker_len > 0 && text[marker_len..].starts_with('.') {
        let (marker, rest) = text.split_at(marker_len + 1);
        return (Some(marker.to_string()), rest.trim_start().to_string());
    }
    (None, text.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub kind: SpanKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Plain,
    Strong,
    Emphasis,
    Code,
}

fn is_inline_whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{200B}'
}

fn is_symbolic(c: char) -> bool {
    c.is_ascii_punctuation()
}

pub fn spans(line: &str) -> Vec<Span> {
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<Span> = Vec::new();
    let mut current = String::new();
    let mut kind = SpanKind::Plain;

    let flush = |out: &mut Vec<Span>, current: &mut String, kind: SpanKind| {
        if !current.is_empty() {
            out.push(Span {
                kind,
                text: std::mem::take(current),
            });
        }
    };

    let mut index = 0usize;
    while index < chars.len() {
        let c = chars[index];
        let toggle_kind = match c {
            '*' => Some(SpanKind::Strong),
            '_' => Some(SpanKind::Emphasis),
            '`' => Some(SpanKind::Code),
            _ => None,
        };

        let toggles = match toggle_kind {
            None => None,
            Some(candidate) => {
                if kind == SpanKind::Code && candidate != SpanKind::Code {
                    None
                } else {
                    let before = index.checked_sub(1).map(|i| chars[i]);
                    let after = chars.get(index + 1).copied();
                    let good =
                        |n: Option<char>| n.is_some_and(|n| !is_inline_whitespace(n) && n != c);
                    let both_symbols =
                        before.is_some_and(is_symbolic) && after.is_some_and(is_symbolic);
                    (!both_symbols && (good(before) || good(after))).then_some(candidate)
                }
            }
        };

        match toggles {
            Some(candidate) => {
                flush(&mut out, &mut current, kind);
                kind = if kind == candidate {
                    SpanKind::Plain
                } else {
                    candidate
                };
            }
            None => current.push(c),
        }
        index += 1;
    }
    flush(&mut out, &mut current, kind);
    out
}

#[cfg(test)]
#[path = "scrolltext_tests.rs"]
mod tests;
