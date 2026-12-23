use super::*;

const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0"><channel>
  <title>Capsule Log</title>
  <link>https://example.test/</link>
  <description>News &amp; notes</description>
  <language>en</language>
  <item>
    <title>First post</title>
    <link>https://example.test/1</link>
    <pubDate>Mon, 01 Jan 2026 00:00:00 GMT</pubDate>
    <description>A &lt;b&gt;bold&lt;/b&gt; summary.</description>
  </item>
  <item>
    <title>Second post</title>
    <link>https://example.test/2</link>
  </item>
</channel></rss>"#;

const ATOM: &str = r#"<?xml version="1.0"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Atom Capsule</title>
  <link href="https://atom.test/" rel="alternate"/>
  <subtitle>An atom feed</subtitle>
  <entry>
    <title>Atom one</title>
    <link href="https://atom.test/a" rel="alternate"/>
    <updated>2026-01-01T00:00:00Z</updated>
    <summary>Plain summary.</summary>
  </entry>
</feed>"#;

const PODCAST_RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0"
  xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"
  xmlns:podcast="https://podcastindex.org/namespace/1.0"
  xmlns:mystery="https://example.test/mystery">
  <channel>
    <title>Field Notes</title>
    <itunes:image href="/art/feed.jpg"/>
    <item>
      <guid isPermaLink="false">episode-42</guid>
      <title>Wetland</title>
      <link>/episodes/42</link>
      <enclosure url="/audio/42.mp3" type="audio/mpeg" length="123456"/>
      <itunes:duration>01:02:03</itunes:duration>
      <itunes:image href="/art/42.jpg"/>
      <podcast:chapters url="/chapters/42.json" type="application/json+chapters"/>
      <podcast:transcript url="/transcripts/42.vtt" type="text/vtt" language="en" rel="captions"/>
      <mystery:waveform bins="32"/>
    </item>
  </channel>
</rss>"#;

#[test]
fn rss_parses_channel_and_items() {
    let feed = parse(RSS).expect("rss");
    assert_eq!(feed.title.as_deref(), Some("Capsule Log"));
    assert_eq!(feed.link.as_deref(), Some("https://example.test/"));
    assert_eq!(feed.subtitle.as_deref(), Some("News & notes"));
    assert_eq!(feed.lang.as_deref(), Some("en"));
    assert_eq!(feed.entries.len(), 2);
    assert_eq!(feed.entries[0].title.as_deref(), Some("First post"));
    assert_eq!(
        feed.entries[0].link.as_deref(),
        Some("https://example.test/1")
    );
    assert_eq!(feed.entries[0].summary.as_deref(), Some("A bold summary."));
    assert_eq!(
        feed.html_stripped, 1,
        "the first item's HTML summary was stripped"
    );
}

#[test]
fn atom_uses_link_href_attributes() {
    let feed = parse(ATOM).expect("atom");
    assert_eq!(feed.title.as_deref(), Some("Atom Capsule"));
    assert_eq!(feed.link.as_deref(), Some("https://atom.test/"));
    assert_eq!(feed.subtitle.as_deref(), Some("An atom feed"));
    assert_eq!(feed.entries.len(), 1);
    assert_eq!(feed.entries[0].link.as_deref(), Some("https://atom.test/a"));
    assert_eq!(
        feed.entries[0].date.as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
}

#[test]
fn podcast_extensions_retain_raw_resources_and_diagnose_unknown_namespaces() {
    let feed = parse(PODCAST_RSS).expect("podcast rss");
    assert_eq!(feed.artwork.as_deref(), Some("/art/feed.jpg"));
    let entry = &feed.entries[0];
    assert_eq!(entry.guid.as_deref(), Some("episode-42"));
    assert_eq!(entry.duration.as_deref(), Some("01:02:03"));
    assert_eq!(entry.artwork.as_deref(), Some("/art/42.jpg"));
    assert_eq!(
        entry.enclosures,
        [FeedEnclosure {
            url: "/audio/42.mp3".into(),
            media_type: Some("audio/mpeg".into()),
            byte_length: Some(123_456),
        }]
    );
    assert_eq!(entry.chapters[0].url, "/chapters/42.json");
    assert_eq!(entry.transcripts[0].url, "/transcripts/42.vtt");
    assert_eq!(entry.transcripts[0].language.as_deref(), Some("en"));
    assert!(
        feed.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("mystery:waveform"))
    );
}

#[test]
fn atom_enclosure_and_id_use_the_same_entry_facts() {
    let feed = parse(
        r#"<feed xmlns="http://www.w3.org/2005/Atom">
              <title>Audio</title>
              <entry>
                <id>tag:example.test,2026:7</id>
                <title>Seven</title>
                <link rel="alternate" href="/seven"/>
                <link rel="enclosure" href="/seven.ogg" type="audio/ogg" length="77"/>
              </entry>
            </feed>"#,
    )
    .unwrap();
    let entry = &feed.entries[0];
    assert_eq!(entry.guid.as_deref(), Some("tag:example.test,2026:7"));
    assert_eq!(entry.link.as_deref(), Some("/seven"));
    assert_eq!(entry.enclosures[0].url, "/seven.ogg");
    assert_eq!(entry.enclosures[0].byte_length, Some(77));
}

#[test]
fn dates_and_bodies_stay_apart() {
    let rss = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/">
  <channel><title>Log</title>
    <item>
      <title>Post</title>
      <guid>post-1</guid>
      <pubDate>Mon, 01 Jan 2026 00:00:00 GMT</pubDate>
      <description>Short &lt;i&gt;teaser&lt;/i&gt;.</description>
      <content:encoded><![CDATA[<p>The <b>whole</b> post.</p>]]></content:encoded>
    </item>
  </channel>
</rss>"#;
    let entry = &parse(rss).unwrap().entries[0];
    assert_eq!(
        entry.published.as_deref(),
        Some("Mon, 01 Jan 2026 00:00:00 GMT")
    );
    assert_eq!(entry.updated, None);
    assert_eq!(entry.summary.as_deref(), Some("Short teaser."));
    assert_eq!(
        entry.content.as_deref(),
        Some("<p>The <b>whole</b> post.</p>")
    );

    let atom = r#"<?xml version="1.0"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Log</title>
  <entry>
    <title>Post</title>
    <id>urn:post:2</id>
    <published>2026-01-01T00:00:00Z</published>
    <updated>2026-02-01T00:00:00Z</updated>
    <content type="html">&lt;p&gt;Only a body.&lt;/p&gt;</content>
  </entry>
</feed>"#;
    let entry = &parse(atom).unwrap().entries[0];
    assert_eq!(entry.date.as_deref(), Some("2026-01-01T00:00:00Z"));
    assert_eq!(entry.published.as_deref(), Some("2026-01-01T00:00:00Z"));
    assert_eq!(entry.updated.as_deref(), Some("2026-02-01T00:00:00Z"));
    assert_eq!(entry.content.as_deref(), Some("<p>Only a body.</p>"));
    assert_eq!(
        entry.summary.as_deref(),
        Some("Only a body."),
        "an entry with no summary shows its stripped body"
    );
}

#[test]
fn truncated_feed_errors() {
    assert!(parse("<rss><channel><title>X").is_err());
}

#[test]
fn strip_html_tags_collapses_whitespace() {
    assert_eq!(strip_html_tags("<p>a   <b>b</b></p>"), "a b");
}

fn atom_entry(body: &str) -> String {
    format!(
        r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Log</title><entry><id>urn:post:3</id>{body}<updated>2026-02-01T00:00:00Z</updated></entry></feed>"#
    )
}

#[test]
fn atom_xhtml_content_keeps_its_markup() {
    let xml = atom_entry(
        r#"<title>Post</title>
           <content type="xhtml">
             <div xmlns="http://www.w3.org/1999/xhtml"><p>Some <b>text</b>.</p></div>
           </content>"#,
    );
    let feed = parse(&xml).unwrap();
    let entry = &feed.entries[0];
    assert_eq!(
        entry.content.as_deref(),
        Some(r#"<div xmlns="http://www.w3.org/1999/xhtml"><p>Some <b>text</b>.</p></div>"#)
    );
    assert_eq!(entry.summary.as_deref(), Some("Some text."));
    assert_eq!(entry.title.as_deref(), Some("Post"));
    assert_eq!(entry.updated.as_deref(), Some("2026-02-01T00:00:00Z"));
    assert_eq!(feed.html_stripped, 1);
}

#[test]
fn atom_xhtml_summary_is_stripped_and_counted() {
    let xml = atom_entry(
        r#"<summary type="xhtml"><div><p>A <i>short</i> note.</p></div></summary>
           <summary>A later summary.</summary>"#,
    );
    let feed = parse(&xml).unwrap();
    assert_eq!(feed.entries[0].summary.as_deref(), Some("A short note."));
    assert_eq!(feed.entries[0].content, None);
    assert_eq!(feed.html_stripped, 1);
}

#[test]
fn atom_xhtml_body_does_not_supply_entry_fields() {
    let xml = atom_entry(
        r#"<content type="xhtml"><div><title>Inner</title><summary>Aside</summary></div></content>
           <title>Outer</title>"#,
    );
    let entry = &parse(&xml).unwrap().entries[0];
    assert_eq!(entry.title.as_deref(), Some("Outer"));
    assert_eq!(
        entry.content.as_deref(),
        Some("<div><title>Inner</title><summary>Aside</summary></div>")
    );
    assert_eq!(entry.summary.as_deref(), Some("InnerAside"));
}

#[test]
fn truncated_xhtml_body_errors() {
    assert!(parse(r#"<feed><entry><content type="xhtml"><div><p>cut"#).is_err());
    assert!(parse(r#"<feed><entry><summary type="xhtml"><div></div>"#).is_err());
}

#[test]
fn atom_xhtml_content_without_elements_is_decoded() {
    for (body, content, summary) in [
        (
            "<![CDATA[<p>Hello <b>world</b></p>]]>",
            "<p>Hello <b>world</b></p>",
            "Hello world",
        ),
        ("&lt;p&gt;Hello&lt;/p&gt;", "<p>Hello</p>", "Hello"),
        ("Fish &amp; chips", "Fish & chips", "Fish & chips"),
    ] {
        let xml = atom_entry(&format!(r#"<content type="xhtml">{body}</content>"#));
        let entry = &parse(&xml).unwrap().entries[0];
        assert_eq!(entry.content.as_deref(), Some(content));
        assert_eq!(entry.summary.as_deref(), Some(summary));
    }
}

#[test]
fn atom_xhtml_summary_without_elements_is_decoded() {
    for (body, summary) in [
        ("<![CDATA[A <i>short</i> note.]]>", "A short note."),
        ("Fish &amp; chips", "Fish & chips"),
    ] {
        let xml = atom_entry(&format!(
            r#"<summary type="xhtml">{body}</summary><content>Longer.</content>"#
        ));
        let entry = &parse(&xml).unwrap().entries[0];
        assert_eq!(entry.summary.as_deref(), Some(summary));
    }
}

#[test]
fn atom_xhtml_body_keeps_its_markup_and_unknown_names() {
    for (body, content) in [
        ("<div>A&nbsp;B</div>", "<div>A&nbsp;B</div>"),
        ("A&nbsp;B", "A\u{a0}B"),
        ("A&unknown;B", "A&unknown;B"),
    ] {
        let xml = atom_entry(&format!(r#"<content type="xhtml">{body}</content>"#));
        let entry = &parse(&xml).unwrap().entries[0];
        assert_eq!(entry.content.as_deref(), Some(content));
    }
}

#[test]
fn names_only_html_defines_are_decoded_everywhere() {
    let xml = r#"<rss version="2.0"><channel>
      <title>Caf&eacute; log</title>
      <item>
        <title><![CDATA[Fish &amp; chips &mdash; caf&eacute;]]></title>
        <description>One&nbsp;two &hellip; &lt;b&gt;three&lt;/b&gt;&amp;hellip;</description>
        <enclosure url="https://example.test/caf&eacute;.mp3" type="audio/mpeg" length="1"/>
      </item>
    </channel></rss>"#;
    let feed = parse(xml).unwrap();
    assert_eq!(feed.title.as_deref(), Some("Caf\u{e9} log"));
    let entry = &feed.entries[0];
    assert_eq!(
        entry.title.as_deref(),
        Some("Fish & chips \u{2014} caf\u{e9}")
    );
    assert_eq!(
        entry.summary.as_deref(),
        Some("One two \u{2026} three\u{2026}")
    );
    assert_eq!(
        entry.enclosures[0].url,
        "https://example.test/caf\u{e9}.mp3"
    );
}

#[test]
fn a_name_nobody_defines_still_refuses_the_feed() {
    assert!(parse("<rss><channel><title>A &unknown; B</title></channel></rss>").is_err());
}

#[test]
fn rss_titles_outside_cdata_are_decoded_once() {
    let feed = parse("<rss><channel><title>Write &amp;amp; for &amp;</title></channel></rss>");
    assert_eq!(feed.unwrap().title.as_deref(), Some("Write &amp; for &"));
}

#[test]
fn atom_titles_are_read_by_their_type() {
    for (title, shown) in [
        (
            r#"<title type="html">Fish &amp;amp; &lt;b&gt;caf&amp;eacute;&lt;/b&gt;</title>"#,
            "Fish & caf\u{e9}",
        ),
        (
            r#"<title type="html"><![CDATA[Fish &amp; <b>caf&eacute;</b>]]></title>"#,
            "Fish & caf\u{e9}",
        ),
        (
            "<title>Write &amp;amp; for &amp; if 1 &lt; 2</title>",
            "Write &amp; for & if 1 < 2",
        ),
        (
            r#"<title type="text"><![CDATA[Write &amp; for &]]></title>"#,
            "Write &amp; for &",
        ),
    ] {
        let entry = &parse(&atom_entry(title)).unwrap().entries[0];
        assert_eq!(entry.title.as_deref(), Some(shown), "{title}");
        let feed = parse(&format!("<feed>{title}</feed>")).unwrap();
        assert_eq!(feed.title.as_deref(), Some(shown), "{title}");
    }
}

#[test]
fn html_summaries_decode_their_character_references() {
    let rss = |body: &str| {
        let xml = format!(
            r#"<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel><title>Log</title><item>{body}</item></channel></rss>"#
        );
        parse(&xml).unwrap().entries.remove(0)
    };
    let described = rss("<description>&lt;p&gt;Fish &amp;amp; chips&lt;/p&gt;</description>");
    assert_eq!(described.summary.as_deref(), Some("Fish & chips"));

    let encoded = rss(
        "<content:encoded><![CDATA[<p>1 &lt; 2 &amp; it&#8217;s &#x201C;so&#x201D;</p>]]></content:encoded>",
    );
    assert_eq!(
        encoded.content.as_deref(),
        Some("<p>1 &lt; 2 &amp; it&#8217;s &#x201C;so&#x201D;</p>")
    );
    assert_eq!(
        encoded.summary.as_deref(),
        Some("1 < 2 & it\u{2019}s \u{201c}so\u{201d}")
    );

    for (body, summary) in [
        (
            r#"<summary type="html">&lt;b&gt;Fish&lt;/b&gt; &amp;amp; chips</summary>"#,
            "Fish & chips",
        ),
        (
            r#"<summary type="xhtml"><div>Fish &amp; <b>chips</b></div></summary>"#,
            "Fish & chips",
        ),
        (
            r#"<content type="html">&lt;p&gt;Fish &amp;amp; chips&lt;/p&gt;</content>"#,
            "Fish & chips",
        ),
    ] {
        let entry = &parse(&atom_entry(body)).unwrap().entries[0];
        assert_eq!(entry.summary.as_deref(), Some(summary), "{body}");
    }
}

#[test]
fn atom_plain_text_keeps_what_looks_like_a_reference() {
    for body in [
        "<summary>Write &amp;amp; for &amp;</summary>",
        r#"<summary type="text">Write &amp;amp; for &amp;</summary>"#,
        "<content>Write &amp;amp; for &amp;</content>",
    ] {
        let entry = &parse(&atom_entry(body)).unwrap().entries[0];
        assert_eq!(
            entry.summary.as_deref(),
            Some("Write &amp; for &"),
            "{body}"
        );
    }
}

#[test]
fn strip_html_tags_leaves_what_is_not_a_known_reference() {
    for text in ["R&D", "a & b; c", "&unknown; x", "&", "&#xD800;"] {
        assert_eq!(strip_html_tags(text), text);
    }
}

#[test]
fn atom_xhtml_titles_keep_their_text() {
    let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom">
      <title type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">Fish &amp; <em>chips</em></div></title>
      <subtitle type="xhtml"><div>A <b>daily</b> log</div></subtitle>
      <entry>
        <id>urn:post:4</id>
        <title type="xhtml"><div>Less: <em> &lt; </em> more</div></title>
        <title>A later title</title>
      </entry>
      <entry><id>urn:post:5</id><title type="xhtml">No <![CDATA[element]]></title></entry>
      <entry><id>urn:post:6</id><title type="xhtml"><div/></title><title>Kept</title></entry>
    </feed>"#;
    let feed = parse(xml).unwrap();
    assert_eq!(feed.title.as_deref(), Some("Fish & chips"));
    assert_eq!(feed.subtitle.as_deref(), Some("A daily log"));
    assert_eq!(feed.entries[0].title.as_deref(), Some("Less: < more"));
    assert_eq!(feed.entries[1].title.as_deref(), Some("No element"));
    assert_eq!(feed.entries[2].title.as_deref(), Some("Kept"));
    assert_eq!(feed.html_stripped, 0);
}
