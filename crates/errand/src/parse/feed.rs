use html_escape::{NAMED_ENTITIES, decode_html_entities};
use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::escape::unescape_with;
use quick_xml::events::Event;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feed {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub link: Option<String>,
    pub lang: Option<String>,
    pub artwork: Option<String>,
    pub entries: Vec<FeedEntry>,
    pub html_stripped: usize,
    pub diagnostics: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedEnclosure {
    pub url: String,
    pub media_type: Option<String>,
    pub byte_length: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PodcastResource {
    pub url: String,
    pub media_type: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PodcastTranscript {
    pub url: String,
    pub media_type: Option<String>,
    pub language: Option<String>,
    pub rel: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedEntry {
    pub guid: Option<String>,
    pub title: Option<String>,
    pub link: Option<String>,
    pub date: Option<String>,
    pub published: Option<String>,
    pub updated: Option<String>,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub enclosures: Vec<FeedEnclosure>,
    pub duration: Option<String>,
    pub artwork: Option<String>,
    pub chapters: Vec<PodcastResource>,
    pub transcripts: Vec<PodcastTranscript>,
}

#[derive(Clone, Debug)]
pub struct FeedError(pub String);

impl std::fmt::Display for FeedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "feed parse error: {}", self.0)
    }
}

impl std::error::Error for FeedError {}

pub fn parse(body: &str) -> Result<Feed, FeedError> {
    let mut reader = Reader::from_str(body);
    let mut buf = Vec::new();
    let mut state = State::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qualified = qualified_name(e.name().as_ref());
                let local = local_name(e.name().as_ref());
                let attributes = element_attributes(&e);
                if state.takes_xhtml_body(&local, &attributes) {
                    let inner = reader.read_text(e.name()).map_err(err)?.into_inner();
                    let text = text_without_elements(&inner);
                    state.set_xhtml_body(&local, text.as_deref().unwrap_or(&inner).trim());
                } else {
                    state.start_element(local.clone());
                    state.literal = state.is_atom_text(&local, &attributes);
                    state.inspect_element(&qualified, &local, attributes);
                }
            }
            Ok(Event::Empty(e)) => {
                let qualified = qualified_name(e.name().as_ref());
                let local = local_name(e.name().as_ref());
                state.inspect_element(&qualified, &local, element_attributes(&e));
            }
            Ok(event @ (Event::Text(_) | Event::GeneralRef(_) | Event::CData(_))) => {
                let text = event_text(&event)?;
                if matches!(event, Event::CData(_)) && state.in_rss_title() {
                    state.append_text(&decode_html_entities(&text));
                } else {
                    state.append_text(&text);
                }
            }
            Ok(Event::End(e)) => {
                let qualified = qualified_name(e.name().as_ref());
                let local = local_name(e.name().as_ref());
                state.end_element(&qualified, &local);
            }
            Ok(Event::Eof) => {
                if !state.path.is_empty() {
                    return Err(FeedError(format!(
                        "feed truncated; unclosed element <{}>",
                        state.path.last().map(String::as_str).unwrap_or("?")
                    )));
                }
                break;
            }
            Err(e) => return Err(err(e)),
            _ => {}
        }
        buf.clear();
    }

    Ok(state.feed)
}

fn event_text(event: &Event) -> Result<String, FeedError> {
    match event {
        Event::Text(text) => {
            let raw: &str = text.as_ref();
            Ok(unescape_with(raw, html_name).map_err(err)?.into_owned())
        }
        Event::GeneralRef(reference) => {
            let name: &str = reference.as_ref();
            let raw = format!("&{name};");
            Ok(unescape_with(&raw, html_name).map_err(err)?.into_owned())
        }
        Event::CData(data) => {
            let raw: &str = data.as_ref();
            Ok(raw.to_string())
        }
        _ => Ok(String::new()),
    }
}

fn html_name(name: &str) -> Option<&'static str> {
    let index = NAMED_ENTITIES
        .binary_search_by(|(known, _)| (*known).cmp(name.as_bytes()))
        .ok()?;
    Some(NAMED_ENTITIES[index].1)
}

fn text_without_elements(inner: &str) -> Option<String> {
    let mut reader = Reader::from_str(inner);
    let mut text = String::new();
    loop {
        match reader.read_event().ok()? {
            Event::Start(_) | Event::Empty(_) => return None,
            Event::Eof => return Some(text),
            event => text.push_str(&event_text(&event).ok()?),
        }
    }
}

pub fn strip_html_tags(input: &str) -> String {
    collapse_whitespace(&decode_html_entities(&without_tags(input)))
}

fn without_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn collapse_whitespace(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut prev_ws = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                collapsed.push(' ');
            }
            prev_ws = true;
        } else {
            collapsed.push(ch);
            prev_ws = false;
        }
    }
    collapsed.trim().to_string()
}

#[derive(Default)]
struct State {
    path: Vec<String>,
    pending_text: String,
    literal: bool,
    literal_content: bool,
    current_entry: Option<FeedEntry>,
    feed: Feed,
}

impl State {
    fn in_entry(&self) -> bool {
        self.path.iter().any(|p| p == "item" || p == "entry")
    }

    fn in_atom(&self) -> bool {
        self.path.first().is_some_and(|root| root == "feed")
    }

    fn in_rss_title(&self) -> bool {
        !self.in_atom() && self.path.last().is_some_and(|name| name == "title")
    }

    fn start_element(&mut self, name: String) {
        self.pending_text.clear();
        if name == "item" || name == "entry" {
            self.current_entry = Some(FeedEntry::default());
            self.literal_content = false;
        }
        self.path.push(name);
    }

    fn is_atom_text(&self, name: &str, attributes: &[(String, String)]) -> bool {
        matches!(name, "content" | "summary" | "subtitle" | "title")
            && self.in_atom()
            && attributes
                .iter()
                .find(|(key, _)| key == "type")
                .is_none_or(|(_, value)| matches!(value.as_str(), "text" | "text/plain"))
    }

    fn takes_xhtml_body(&self, name: &str, attributes: &[(String, String)]) -> bool {
        let taken = match self.path.last().map(String::as_str) {
            Some("entry") => matches!(name, "content" | "summary" | "title"),
            Some("feed") => matches!(name, "title" | "subtitle"),
            _ => false,
        };
        taken
            && attributes
                .iter()
                .any(|(key, value)| key == "type" && value == "xhtml")
    }

    fn set_xhtml_body(&mut self, name: &str, inner: &str) {
        if matches!(name, "title" | "subtitle") {
            let text = strip_html_tags(inner);
            let slot = match &mut self.current_entry {
                Some(entry) => &mut entry.title,
                None if name == "title" => &mut self.feed.title,
                None => &mut self.feed.subtitle,
            };
            if slot.is_none() && !text.is_empty() {
                *slot = Some(text);
            }
            return;
        }
        let Some(entry) = &mut self.current_entry else {
            return;
        };
        if inner.is_empty() {
            return;
        }
        if name == "summary" {
            set_summary(entry, &mut self.feed.html_stripped, inner, false);
        } else if entry.content.is_none() {
            entry.content = Some(inner.to_string());
        }
    }

    fn set_link(&mut self, href: String) {
        if self.in_entry() {
            if let Some(entry) = &mut self.current_entry {
                if entry.link.is_none() {
                    entry.link = Some(href);
                }
            }
        } else if self.feed.link.is_none() {
            self.feed.link = Some(href);
        }
    }

    fn inspect_element(&mut self, qualified: &str, local: &str, attributes: Vec<(String, String)>) {
        if let Some(prefix) = qualified.split_once(':').map(|(prefix, _)| prefix)
            && !matches!(prefix, "atom" | "rss" | "itunes" | "podcast")
        {
            let scope = if self.in_entry() { "entry" } else { "feed" };
            self.feed.diagnostics.push(format!(
                "unsupported extension element <{qualified}> in {scope}"
            ));
        }

        let attribute = |name: &str| {
            attributes
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        };
        match (qualified, local) {
            (_, "link") => {
                let Some(href) = attribute("href") else {
                    return;
                };
                if attribute("rel").as_deref() == Some("enclosure") {
                    let byte_length =
                        parsed_length(attribute("length"), &mut self.feed.diagnostics);
                    self.push_enclosure(href, attribute("type"), byte_length);
                } else if attribute("rel")
                    .as_deref()
                    .is_none_or(|rel| rel == "alternate")
                {
                    self.set_link(href);
                }
            }
            (_, "enclosure") => {
                if let Some(url) = attribute("url") {
                    let byte_length =
                        parsed_length(attribute("length"), &mut self.feed.diagnostics);
                    self.push_enclosure(url, attribute("type"), byte_length);
                }
            }
            ("itunes:image", _) => {
                if let Some(href) = attribute("href") {
                    if let Some(entry) = &mut self.current_entry {
                        entry.artwork.get_or_insert(href);
                    } else {
                        self.feed.artwork.get_or_insert(href);
                    }
                }
            }
            ("podcast:chapters", _) => {
                if let (Some(entry), Some(url)) = (&mut self.current_entry, attribute("url")) {
                    entry.chapters.push(PodcastResource {
                        url,
                        media_type: attribute("type"),
                    });
                }
            }
            ("podcast:transcript", _) => {
                if let (Some(entry), Some(url)) = (&mut self.current_entry, attribute("url")) {
                    entry.transcripts.push(PodcastTranscript {
                        url,
                        media_type: attribute("type"),
                        language: attribute("language"),
                        rel: attribute("rel"),
                    });
                }
            }
            _ => {}
        }
    }

    fn push_enclosure(
        &mut self,
        url: String,
        media_type: Option<String>,
        byte_length: Option<u64>,
    ) {
        if let Some(entry) = &mut self.current_entry {
            entry.enclosures.push(FeedEnclosure {
                url,
                media_type,
                byte_length,
            });
        }
    }

    fn end_element(&mut self, qualified: &str, name: &str) {
        let text = std::mem::take(&mut self.pending_text);
        let trimmed = text.trim();
        let html_title = self.in_atom() && !self.literal;
        let parent = self.path.iter().rev().nth(1).map(String::as_str);

        if !trimmed.is_empty() {
            if let Some(entry) = &mut self.current_entry {
                match name {
                    "guid" | "id" => {
                        if entry.guid.is_none() {
                            entry.guid = Some(trimmed.to_string());
                        }
                    }
                    "title" => {
                        if entry.title.is_none() {
                            entry.title = Some(title_text(trimmed, html_title));
                        }
                    }
                    "link" => {
                        if entry.link.is_none() {
                            entry.link = Some(trimmed.to_string());
                        }
                    }
                    "pubDate" | "published" | "updated" => {
                        if entry.date.is_none() {
                            entry.date = Some(trimmed.to_string());
                        }
                        let slot = if name == "updated" {
                            &mut entry.updated
                        } else {
                            &mut entry.published
                        };
                        if slot.is_none() {
                            *slot = Some(trimmed.to_string());
                        }
                    }
                    "encoded" if qualified == "content:encoded" => {
                        if entry.content.is_none() {
                            entry.content = Some(trimmed.to_string());
                        }
                    }
                    "content" => {
                        if entry.content.is_none() {
                            entry.content = Some(trimmed.to_string());
                            self.literal_content = self.literal;
                        }
                    }
                    "description" | "summary" => {
                        set_summary(entry, &mut self.feed.html_stripped, trimmed, self.literal);
                    }
                    "duration" if qualified == "itunes:duration" => {
                        if entry.duration.is_none() {
                            entry.duration = Some(trimmed.to_string());
                        }
                    }
                    _ => {}
                }
            } else {
                match name {
                    "title" => {
                        if matches!(parent, Some("channel") | Some("feed"))
                            && self.feed.title.is_none()
                        {
                            self.feed.title = Some(title_text(trimmed, html_title));
                        }
                    }
                    "subtitle" | "description" => {
                        if matches!(parent, Some("channel") | Some("feed"))
                            && self.feed.subtitle.is_none()
                        {
                            self.feed.subtitle = Some(shown_text(trimmed, self.literal));
                        }
                    }
                    "link" => {
                        if matches!(parent, Some("channel")) && self.feed.link.is_none() {
                            self.feed.link = Some(trimmed.to_string());
                        }
                    }
                    "language" => {
                        if matches!(parent, Some("channel")) && self.feed.lang.is_none() {
                            self.feed.lang = Some(trimmed.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }

        let popped = self.path.pop();
        if popped.as_deref() == Some("item") || popped.as_deref() == Some("entry") {
            if let Some(mut entry) = self.current_entry.take() {
                if entry.summary.is_none() {
                    if let Some(content) = &entry.content {
                        if content.contains('<') {
                            self.feed.html_stripped += 1;
                        }
                        entry.summary = Some(shown_text(content, self.literal_content));
                    }
                }
                if entry.title.is_some()
                    || entry.link.is_some()
                    || entry.guid.is_some()
                    || !entry.enclosures.is_empty()
                    || entry.summary.is_some()
                {
                    self.feed.entries.push(entry);
                }
            }
        }
    }

    fn append_text(&mut self, text: &str) {
        self.pending_text.push_str(text);
    }
}

fn title_text(title: &str, html: bool) -> String {
    if html {
        strip_html_tags(title)
    } else {
        title.to_string()
    }
}

fn shown_text(body: &str, literal: bool) -> String {
    if literal {
        collapse_whitespace(&without_tags(body))
    } else {
        strip_html_tags(body)
    }
}

fn set_summary(entry: &mut FeedEntry, html_stripped: &mut usize, text: &str, literal: bool) {
    if entry.summary.is_none() {
        entry.summary = Some(shown_text(text, literal));
        if text.contains('<') {
            *html_stripped += 1;
        }
    }
}

fn local_name(qualified: &str) -> String {
    qualified.rsplit(':').next().unwrap_or(qualified).to_string()
}

fn qualified_name(qualified: &str) -> String {
    qualified.to_string()
}

fn element_attributes(element: &quick_xml::events::BytesStart<'_>) -> Vec<(String, String)> {
    element
        .attributes()
        .flatten()
        .filter_map(|attribute| {
            let key = attribute.key.local_name().as_ref().to_string();
            let value = attribute
                .normalized_value_with(XmlVersion::Implicit1_0, 1, html_name)
                .ok()?
                .into_owned();
            (!value.is_empty()).then_some((key, value))
        })
        .collect()
}

fn parsed_length(raw: Option<String>, diagnostics: &mut Vec<String>) -> Option<u64> {
    let raw = raw?;
    match raw.parse() {
        Ok(length) => Some(length),
        Err(_) => {
            diagnostics.push(format!("invalid enclosure length {raw:?}"));
            None
        }
    }
}

fn err<E: std::fmt::Display>(e: E) -> FeedError {
    FeedError(e.to_string())
}

#[cfg(test)]
mod tests;
