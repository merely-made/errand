use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockType {
    Paragraph,
    Heading(u8),
    Link,
    InputLink,
    InteractiveLink,
    AlternateService,
    Blockquote,
    Preformatted,
    Metadata,
    Unknown(u8),
}

impl BlockType {
    pub fn value(self) -> u8 {
        match self {
            Self::Paragraph => 0x00,
            Self::Heading(level) => level.clamp(1, 6),
            Self::Link => 0x08,
            Self::InputLink => 0x09,
            Self::InteractiveLink => 0x0A,
            Self::AlternateService => 0x0B,
            Self::Blockquote => 0x0C,
            Self::Preformatted => 0x0D,
            Self::Metadata => 0x0F,
            Self::Unknown(value) => value & 0x0F,
        }
    }

    fn from_value(value: u8) -> Self {
        match value {
            0x00 => Self::Paragraph,
            0x01..=0x06 => Self::Heading(value),
            0x08 => Self::Link,
            0x09 => Self::InputLink,
            0x0A => Self::InteractiveLink,
            0x0B => Self::AlternateService,
            0x0C => Self::Blockquote,
            0x0D => Self::Preformatted,
            0x0F => Self::Metadata,
            other => Self::Unknown(other),
        }
    }

    pub fn is_link(self) -> bool {
        matches!(
            self,
            Self::Link | Self::InputLink | Self::InteractiveLink | Self::AlternateService
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoding {
    Tron8,
    Pc,
    Iso2022,
    Tron8Rtl,
    Iso2022Rtl,
    Unknown(u8),
}

impl Encoding {
    pub fn value(self) -> u8 {
        match self {
            Self::Tron8 => 0x00,
            Self::Pc => 0x10,
            Self::Iso2022 => 0x20,
            Self::Tron8Rtl => 0x80,
            Self::Iso2022Rtl => 0xA0,
            Self::Unknown(value) => value & 0xF0,
        }
    }

    fn from_value(value: u8) -> Self {
        match value {
            0x00 => Self::Tron8,
            0x10 => Self::Pc,
            0x20 => Self::Iso2022,
            0x80 => Self::Tron8Rtl,
            0xA0 => Self::Iso2022Rtl,
            other => Self::Unknown(other),
        }
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, Self::Tron8Rtl | Self::Iso2022Rtl)
    }
}

pub mod control {
    pub const ITEM_MARKER: u8 = 0x02;
    pub const ANNOTATION_START: u8 = 0x05;
    pub const SUBBLOCK_SEPARATOR: u8 = 0x06;
    pub const SUBBLOCK_END: u8 = 0x07;
    pub const TAB: u8 = 0x09;
    pub const LINE_BREAK: u8 = 0x0A;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub block_type: BlockType,
    pub encoding: Encoding,
    pub attribute: Vec<u8>,
    pub body: Vec<u8>,
}

impl Block {
    pub fn new(block_type: BlockType, encoding: Encoding, body: impl Into<Vec<u8>>) -> Self {
        Self {
            block_type,
            encoding,
            attribute: Vec::new(),
            body: body.into(),
        }
    }

    pub fn link(url: impl Into<Vec<u8>>, text: impl Into<Vec<u8>>, encoding: Encoding) -> Self {
        Self {
            block_type: BlockType::Link,
            encoding,
            attribute: url.into(),
            body: text.into(),
        }
    }

    pub fn url(&self) -> Option<&str> {
        if !self.block_type.is_link() {
            return None;
        }
        let end = self
            .attribute
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(self.attribute.len());
        let url = &self.attribute[..end];
        url.is_ascii()
            .then(|| core::str::from_utf8(url).ok())
            .flatten()
    }

    pub fn tag(&self) -> u8 {
        self.encoding.value() | self.block_type.value()
    }

    pub fn encode_to(&self, out: &mut Vec<u8>) -> Result<(), DocumentError> {
        let attribute_len =
            u16::try_from(self.attribute.len()).map_err(|_| DocumentError::AttributeTooLong)?;
        if self.body.len() > MAX_BODY {
            return Err(DocumentError::BodyTooLong);
        }
        out.push(self.tag());
        out.extend_from_slice(&attribute_len.to_be_bytes());
        out.extend_from_slice(&self.attribute);
        let body_len = (self.body.len() as u32).to_be_bytes();
        out.extend_from_slice(&body_len[1..]);
        out.extend_from_slice(&self.body);
        Ok(())
    }
}

pub const MAX_BODY: usize = 0xFF_FFFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentError {
    Truncated,
    AttributeTooLong,
    BodyTooLong,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Truncated => "document ends part-way through a block",
            Self::AttributeTooLong => "attribute exceeds 65535 bytes",
            Self::BodyTooLong => "body exceeds 16777215 bytes",
        })
    }
}

impl core::error::Error for DocumentError {}

pub fn parse(bytes: &[u8]) -> Result<Vec<Block>, DocumentError> {
    Blocks::new(bytes).collect()
}

pub fn encode(blocks: &[Block]) -> Result<Vec<u8>, DocumentError> {
    let mut out = Vec::new();
    for block in blocks {
        block.encode_to(&mut out)?;
    }
    Ok(out)
}

pub struct Blocks<'a> {
    rest: &'a [u8],
}

impl<'a> Blocks<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }
}

impl Iterator for Blocks<'_> {
    type Item = Result<Block, DocumentError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        Some(self.read())
    }
}

impl Blocks<'_> {
    fn take(&mut self, count: usize) -> Result<&[u8], DocumentError> {
        if self.rest.len() < count {
            self.rest = &[];
            return Err(DocumentError::Truncated);
        }
        let (head, tail) = self.rest.split_at(count);
        self.rest = tail;
        Ok(head)
    }

    fn read(&mut self) -> Result<Block, DocumentError> {
        let tag = self.take(1)?[0];
        let attribute_len = {
            let bytes = self.take(2)?;
            usize::from(u16::from_be_bytes([bytes[0], bytes[1]]))
        };
        let attribute = self.take(attribute_len)?.to_vec();
        let body_len = {
            let bytes = self.take(3)?;
            u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]) as usize
        };
        let body = self.take(body_len)?.to_vec();

        Ok(Block {
            block_type: BlockType::from_value(tag & 0x0F),
            encoding: Encoding::from_value(tag & 0xF0),
            attribute,
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_byte_packs_encoding_over_type() {
        let block = Block {
            block_type: BlockType::Heading(3),
            encoding: Encoding::Iso2022Rtl,
            attribute: b"sec-3".to_vec(),
            body: b"a heading".to_vec(),
        };
        assert_eq!(block.tag(), 0xA3);

        let round = parse(&encode(std::slice::from_ref(&block)).unwrap()).unwrap();
        assert_eq!(round, vec![block]);
    }

    #[test]
    fn a_non_ascii_encoding_does_not_disguise_the_block_type() {
        let blocks = parse(&[0xA3, 0, 0, 0, 0, 0]).unwrap();
        assert_eq!(blocks[0].block_type, BlockType::Heading(3));
        assert_eq!(blocks[0].encoding, Encoding::Iso2022Rtl);
        assert!(blocks[0].encoding.is_rtl());
    }

    #[test]
    fn a_body_length_is_twenty_four_bits_big_endian() {
        let body = vec![b'x'; 65536];
        let block = Block::new(BlockType::Paragraph, Encoding::Pc, body.clone());
        let encoded = encode(&[block]).unwrap();
        assert_eq!(&encoded[3..6], &[0x01, 0x00, 0x00]);
        assert_eq!(parse(&encoded).unwrap()[0].body, body);
    }

    #[test]
    fn a_link_url_stops_at_a_null() {
        let block = Block::link(
            b"scorpion://example.com/page\0ignored".to_vec(),
            b"click".to_vec(),
            Encoding::Pc,
        );
        assert_eq!(block.url(), Some("scorpion://example.com/page"));
    }

    #[test]
    fn a_non_ascii_link_url_is_refused_rather_than_guessed() {
        let block = Block::link(vec![0xFF, 0xFE], b"click".to_vec(), Encoding::Pc);
        assert_eq!(block.url(), None);
    }

    #[test]
    fn only_link_blocks_have_urls() {
        let paragraph = Block::new(BlockType::Paragraph, Encoding::Pc, b"text".to_vec());
        assert_eq!(paragraph.url(), None);
        assert!(BlockType::AlternateService.is_link());
        assert!(!BlockType::Preformatted.is_link());
    }

    #[test]
    fn an_unknown_block_type_is_carried_not_dropped() {
        let blocks = parse(&[0x0E, 0, 0, 0, 0, 1, b'?']).unwrap();
        assert_eq!(blocks[0].block_type, BlockType::Unknown(0x0E));
        assert_eq!(blocks[0].body, b"?");
    }

    #[test]
    fn a_truncated_document_reports_truncation_and_stops() {
        let mut bytes = vec![0x00, 0, 0];
        bytes.extend_from_slice(&[0x00, 0x01, 0x2C]);
        bytes.extend_from_slice(b"ab");
        assert_eq!(parse(&bytes), Err(DocumentError::Truncated));

        let errors: Vec<_> = Blocks::new(&bytes).collect();
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn several_blocks_round_trip_in_order() {
        let blocks = vec![
            Block {
                block_type: BlockType::Heading(1),
                encoding: Encoding::Pc,
                attribute: b"top".to_vec(),
                body: b"Title".to_vec(),
            },
            Block::new(BlockType::Paragraph, Encoding::Pc, b"Some text.".to_vec()),
            Block::link(
                b"scorpion://example.com/next".to_vec(),
                b"Next".to_vec(),
                Encoding::Pc,
            ),
            Block::new(
                BlockType::Preformatted,
                Encoding::Pc,
                b"line one\nline two".to_vec(),
            ),
        ];
        assert_eq!(parse(&encode(&blocks).unwrap()).unwrap(), blocks);
    }

    #[test]
    fn an_empty_document_holds_no_blocks() {
        assert_eq!(parse(&[]).unwrap(), Vec::new());
    }

    #[test]
    fn an_attribute_too_long_is_refused_at_encode_time() {
        let block = Block {
            block_type: BlockType::Link,
            encoding: Encoding::Pc,
            attribute: vec![b'x'; 65536],
            body: Vec::new(),
        };
        assert_eq!(encode(&[block]), Err(DocumentError::AttributeTooLong));
    }
}
