use scorpion_protocol::document::{self, Block, BlockType, Encoding};
use scorpion_protocol::{Header, Request};

fn noise(seed: u32, len: usize) -> Vec<u8> {
    (0..len as u32)
        .map(|i| {
            (seed
                .wrapping_mul(2_654_435_761)
                .wrapping_add(i.wrapping_mul(40_503))
                >> 8) as u8
        })
        .collect()
}

#[test]
fn arbitrary_bytes_never_panic_the_document_parser() {
    for seed in 0..4096u32 {
        for len in [0usize, 1, 2, 3, 5, 6, 7, 9, 17, 64] {
            let _ = document::parse(&noise(seed, len));
        }
    }
}

#[test]
fn a_declared_body_larger_than_the_input_allocates_nothing() {
    let bytes = [0x00u8, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0x41];
    assert_eq!(
        document::parse(&bytes),
        Err(document::DocumentError::Truncated)
    );

    let bytes = [0x00u8, 0xFF, 0xFF, 0x41];
    assert_eq!(
        document::parse(&bytes),
        Err(document::DocumentError::Truncated)
    );
}

#[test]
fn a_truncated_document_iterator_terminates() {
    for seed in 0..256u32 {
        let bytes = noise(seed, 9);
        let count = document::Blocks::new(&bytes).take(1000).count();
        assert!(count < 1000, "iterator did not terminate on seed {seed}");
    }
}

#[test]
fn every_truncation_of_a_valid_document_is_survivable() {
    let blocks = vec![
        Block {
            block_type: BlockType::Heading(1),
            encoding: Encoding::Pc,
            attribute: b"top".to_vec(),
            body: b"Title".to_vec(),
        },
        Block::link(
            b"scorpion://example.com/x".to_vec(),
            b"Next".to_vec(),
            Encoding::Pc,
        ),
    ];
    let encoded = document::encode(&blocks).unwrap();
    for length in 0..encoded.len() {
        let _ = document::parse(&encoded[..length]);
    }
}

#[test]
fn a_link_url_of_arbitrary_bytes_never_panics() {
    for seed in 0..512u32 {
        let block = Block::link(noise(seed, 24), noise(seed ^ 0xFF, 8), Encoding::Iso2022);
        let _ = block.url();
    }
}

#[test]
fn arbitrary_text_never_panics_the_request_parser() {
    let cases = [
        "",
        " ",
        "R",
        "R ",
        "R  ",
        "\r\n",
        "\n",
        "R\r\n",
        " \r\n",
        "\u{e9} scorpion://x/",
        "\u{1F600} scorpion://x/",
        "R\u{1F600} scorpion://x/",
        "R\u{0}scorpion://x/",
        "R scorpion://\u{1F600}/",
        "S@ scorpion://x/",
        "S@@@ scorpion://x/",
        "R- scorpion://x/",
        "R-1- scorpion://x/",
        "R99999999999999999999- scorpion://x/",
        "M\u{e9} scorpion://x/",
        "I\u{7f} scorpion://x/",
        ":// scorpion://x/",
        "R :",
        "R ::::",
    ];
    for case in cases {
        let _ = Request::parse(case);
    }
    for seed in 0..1024u32 {
        let bytes = noise(seed, 24);
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let _ = Request::parse(text);
        }
        let _ = Request::parse(&String::from_utf8_lossy(&bytes));
    }
}

#[test]
fn arbitrary_text_never_panics_the_response_parser() {
    let cases = [
        "",
        "2",
        "20",
        "20 ",
        "2\u{e9}",
        "\u{1F600}0 x",
        "20\u{1F600}",
        "90 nine is not a class",
        "99",
        "0",
        "  ",
        "20  ",
        "\r\n",
        "20\r\n",
        "20 ? ",
        "20 ?",
        "44 99999999999999999999 msg",
        "60",
        "60 ",
        "60 =",
        "60 \u{1F600}/path text",
        "81",
        "82 ",
    ];
    for case in cases {
        let _ = Header::parse(case);
    }
    for seed in 0..1024u32 {
        let bytes = noise(seed, 24);
        let _ = Header::parse(&String::from_utf8_lossy(&bytes));
    }
}

#[test]
fn a_status_line_with_a_multibyte_char_after_the_code_is_handled() {
    let header = Header::parse("20\u{e9}nonsense");
    assert!(
        header.is_err(),
        "a status code not followed by a space is malformed, not parameterless"
    );
}

#[test]
fn every_request_round_trips_through_its_own_wire_form() {
    for seed in 0..2048u32 {
        let text = String::from_utf8_lossy(&noise(seed, 32)).into_owned();
        let Ok(request) = Request::parse(&text) else {
            continue;
        };
        let wire = request.to_wire();
        let Ok(rendered) = String::from_utf8(wire) else {
            panic!("a parsed request rendered to invalid UTF-8: {request:?}");
        };
        let reparsed = Request::parse(&rendered).expect("a rendered request must reparse");
        assert_eq!(
            reparsed.subprotocol, request.subprotocol,
            "subprotocol changed across a round trip of {text:?}"
        );
        assert_eq!(
            reparsed.parameter, request.parameter,
            "parameter changed across a round trip of {text:?}"
        );
    }
}

#[test]
fn a_header_round_trips_through_its_own_wire_form() {
    for seed in 0..2048u32 {
        let text = String::from_utf8_lossy(&noise(seed, 32)).into_owned();
        let Ok(header) = Header::parse(&text) else {
            continue;
        };
        let rendered = String::from_utf8(header.to_wire()).expect("valid UTF-8");
        let reparsed = Header::parse(&rendered).expect("a rendered header must reparse");
        assert_eq!(
            reparsed.status, header.status,
            "status changed across a round trip of {text:?}"
        );
        assert_eq!(
            reparsed.parameters, header.parameters,
            "parameters changed across a round trip of {text:?}"
        );
    }
}
