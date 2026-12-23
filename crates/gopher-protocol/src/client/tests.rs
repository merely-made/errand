use super::*;

fn split(u: &str) -> (char, String) {
    split_path(&Url::parse(u).unwrap())
}

#[test]
fn root_path_is_a_menu() {
    assert_eq!(split("gopher://example.org/"), ('1', String::new()));
    assert_eq!(split("gopher://example.org"), ('1', String::new()));
}

#[test]
fn type_and_selector_split_at_the_first_char() {
    assert_eq!(
        split("gopher://example.org/0/about.txt"),
        ('0', "/about.txt".into())
    );
    assert_eq!(split("gopher://example.org/1/dir"), ('1', "/dir".into()));
}

#[test]
fn mime_inference() {
    assert_eq!(mime_for_item_type('0'), "text/plain");
    assert_eq!(mime_for_item_type('1'), "application/gopher-menu");
    assert_eq!(mime_for_item_type('9'), "application/octet-stream");
}

#[tokio::test]
async fn a_url_without_a_host_is_refused_before_connecting() {
    let error = fetch("gopher:///0/x").await.unwrap_err();
    assert!(matches!(error, ClientError::BadUrl(_)), "got {error:?}");
}

#[test]
fn plus_tokens_match_the_spec() {
    assert_eq!(PlusRequest::Item(None).token(), "+");
    assert_eq!(
        PlusRequest::Item(Some("text/plain".into())).token(),
        "+text/plain"
    );
    assert_eq!(PlusRequest::Attributes.token(), "!");
    assert_eq!(PlusRequest::DirectoryAttributes.token(), "$");
}

#[test]
fn the_period_terminator_goes_but_the_last_newline_stays() {
    assert_eq!(
        strip_period_terminator(b"one\r\ntwo\r\n.\r\n".to_vec()),
        b"one\r\ntwo\r\n".to_vec()
    );
    assert_eq!(
        strip_period_terminator(b"one\ntwo\n.\n".to_vec()),
        b"one\ntwo\n".to_vec()
    );
}

#[test]
fn a_body_that_merely_ends_in_a_period_is_left_alone() {
    assert_eq!(
        strip_period_terminator(b"see fig. 1.".to_vec()),
        b"see fig. 1.".to_vec()
    );
}

fn line(url: &str) -> Result<String, ClientError> {
    request_line(&Url::parse(url).unwrap(), &FetchOptions::default())
        .map(|(_, line)| String::from_utf8(line).unwrap())
}

#[test]
fn a_selector_is_sent_as_the_menu_wrote_it() {
    assert_eq!(
        line("gopher://h/0/my file.txt").unwrap(),
        "/my file.txt\r\n"
    );
    assert_eq!(line("gopher://h/1/cgi?list").unwrap(), "/cgi?list\r\n");
    assert_eq!(
        line("gopher://h/7/find?two%20words").unwrap(),
        "/find\ttwo words\r\n"
    );
    assert_eq!(
        line("gopher://h/7/find%09words").unwrap(),
        "/find\twords\r\n"
    );
}

#[test]
fn an_address_cannot_send_a_second_line() {
    for url in [
        "gopher://h/0/a%0D%0AQUIT",
        "gopher://h/7/find?a%0aQUIT",
        "gopher://h/0/%00",
    ] {
        assert!(matches!(line(url), Err(ClientError::BadUrl(_))), "{url}");
    }
}

#[tokio::test]
async fn a_page_is_read_over_the_callers_connection() {
    let (ours, mut theirs) = tokio::io::duplex(1024);
    let server = tokio::spawn(async move {
        let mut asked = [0; 64];
        let count = theirs.read(&mut asked).await.unwrap();
        theirs.write_all(b"iHello\t\t\t70\r\n.\r\n").await.unwrap();
        String::from_utf8(asked[..count].to_vec()).unwrap()
    });
    let url = Url::parse("gopher://h/1/garden").unwrap();
    let read = fetch_url_over(&url, ours, &FetchOptions::default())
        .await
        .unwrap();
    assert_eq!(read.mime, "application/gopher-menu");
    assert_eq!(read.body, b"iHello\t\t\t70\r\n.\r\n");
    assert_eq!(server.await.unwrap(), "/garden\r\n");
}
