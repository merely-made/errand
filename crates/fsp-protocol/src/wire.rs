pub const DEFAULT_PORT: u16 = 21;

pub const HEADER_LEN: usize = 12;

pub const MAX_PAYLOAD: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    Version = 0x10,
    Err = 0x40,
    GetDir = 0x41,
    GetFile = 0x42,
    UpLoad = 0x43,
    Install = 0x44,
    DelFile = 0x45,
    DelDir = 0x46,
    GetPro = 0x47,
    SetPro = 0x48,
    MakeDir = 0x49,
    Bye = 0x4A,
    GrabFile = 0x4B,
    GrabDone = 0x4C,
    Stat = 0x4D,
    Rename = 0x4E,
    ChPassw = 0x4F,
}

impl Command {
    pub fn from_code(code: u8) -> Option<Self> {
        use Command::*;
        Some(match code {
            0x10 => Version,
            0x40 => Err,
            0x41 => GetDir,
            0x42 => GetFile,
            0x43 => UpLoad,
            0x44 => Install,
            0x45 => DelFile,
            0x46 => DelDir,
            0x47 => GetPro,
            0x48 => SetPro,
            0x49 => MakeDir,
            0x4A => Bye,
            0x4B => GrabFile,
            0x4C => GrabDone,
            0x4D => Stat,
            0x4E => Rename,
            0x4F => ChPassw,
            _ => return None,
        })
    }

    pub fn code(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    ServerToClient,
    ClientToServer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub command: u8,
    pub key: u16,
    pub sequence: u16,
    pub data_length: u16,
    pub file_position: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub header: Header,
    pub data: Vec<u8>,
    pub extra: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    TooShort,
    LengthOverrun { claimed: usize, available: usize },
    BadChecksum { expected: u8, found: u8 },
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooShort => write!(f, "packet shorter than a 12-byte header"),
            Self::LengthOverrun { claimed, available } => {
                write!(f, "data length {claimed} exceeds {available} available")
            }
            Self::BadChecksum { expected, found } => {
                write!(
                    f,
                    "checksum mismatch: expected {expected:#04x}, found {found:#04x}"
                )
            }
        }
    }
}

impl std::error::Error for DecodeError {}

pub fn checksum(packet: &[u8], direction: Direction) -> u8 {
    let mut sum: u32 = match direction {
        Direction::ServerToClient => 0,
        Direction::ClientToServer => packet.len() as u32,
    };
    for (index, byte) in packet.iter().enumerate() {
        if index != 1 {
            sum = sum.wrapping_add(u32::from(*byte));
        }
    }
    (sum + (sum >> 8)) as u8
}

pub fn encode(packet: &Packet, direction: Direction) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + packet.data.len() + packet.extra.len());
    out.push(packet.header.command);
    out.push(0);
    out.extend_from_slice(&packet.header.key.to_be_bytes());
    out.extend_from_slice(&packet.header.sequence.to_be_bytes());
    out.extend_from_slice(&packet.header.data_length.to_be_bytes());
    out.extend_from_slice(&packet.header.file_position.to_be_bytes());
    out.extend_from_slice(&packet.data);
    out.extend_from_slice(&packet.extra);

    out[1] = checksum(&out, direction);
    out
}

pub fn decode(bytes: &[u8], direction: Direction) -> Result<Packet, DecodeError> {
    if bytes.len() < HEADER_LEN {
        return Err(DecodeError::TooShort);
    }
    let found = bytes[1];
    let expected = checksum(bytes, direction);
    if found != expected {
        return Err(DecodeError::BadChecksum { expected, found });
    }

    let header = Header {
        command: bytes[0],
        key: u16::from_be_bytes([bytes[2], bytes[3]]),
        sequence: u16::from_be_bytes([bytes[4], bytes[5]]),
        data_length: u16::from_be_bytes([bytes[6], bytes[7]]),
        file_position: u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
    };

    let data_length = usize::from(header.data_length);
    let available = bytes.len() - HEADER_LEN;
    if data_length > available {
        return Err(DecodeError::LengthOverrun {
            claimed: data_length,
            available,
        });
    }

    Ok(Packet {
        header,
        data: bytes[HEADER_LEN..HEADER_LEN + data_length].to_vec(),
        extra: bytes[HEADER_LEN + data_length..].to_vec(),
    })
}

pub const RDTYPE_END: u8 = 0x00;
pub const RDTYPE_FILE: u8 = 0x01;
pub const RDTYPE_DIR: u8 = 0x02;
pub const RDTYPE_SKIP: u8 = 0x2A;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub time: u32,
    pub size: u32,
    pub kind: EntryKind,
    pub name: String,
}

pub fn parse_directory(block: &[u8]) -> Vec<DirEntry> {
    parse_directory_bounded(block, usize::MAX)
        .expect("entry count cannot exceed usize::MAX")
        .entries
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryBlock {
    pub entries: Vec<DirEntry>,
    pub finished: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectoryLimitExceeded {
    pub max_entries: usize,
}

impl std::fmt::Display for DirectoryLimitExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "directory block exceeds {} entries", self.max_entries)
    }
}
impl std::error::Error for DirectoryLimitExceeded {}

pub fn parse_directory_bounded(
    block: &[u8],
    max_entries: usize,
) -> Result<DirectoryBlock, DirectoryLimitExceeded> {
    let mut entries = Vec::new();
    let mut at = 0usize;
    let mut finished = false;

    while at + 9 <= block.len() {
        let time = u32::from_be_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
        let size = u32::from_be_bytes([block[at + 4], block[at + 5], block[at + 6], block[at + 7]]);
        let kind_byte = block[at + 8];

        if kind_byte == RDTYPE_END {
            finished = true;
            break;
        }
        if kind_byte == RDTYPE_SKIP {
            break;
        }

        let name_start = at + 9;
        let Some(nul) = block[name_start..].iter().position(|b| *b == 0) else {
            break;
        };
        if let Some(kind) = match kind_byte {
            RDTYPE_FILE => Some(EntryKind::File),
            RDTYPE_DIR => Some(EntryKind::Directory),
            _ => None,
        } {
            if entries.len() == max_entries {
                return Err(DirectoryLimitExceeded { max_entries });
            }
            let name = String::from_utf8_lossy(&block[name_start..name_start + nul]).to_string();
            entries.push(DirEntry {
                time,
                size,
                kind,
                name,
            });
        }

        let end = name_start + nul + 1;
        at = end.div_ceil(4) * 4;
    }
    Ok(DirectoryBlock { entries, finished })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(command: Command, data: &[u8]) -> Packet {
        Packet {
            header: Header {
                command: command.code(),
                key: 0xBEEF,
                sequence: 0x1234,
                data_length: data.len() as u16,
                file_position: 0,
            },
            data: data.to_vec(),
            extra: Vec::new(),
        }
    }

    #[test]
    fn the_header_is_twelve_bytes_in_network_order() {
        let bytes = encode(&packet(Command::GetFile, b"hi"), Direction::ClientToServer);
        assert_eq!(bytes.len(), HEADER_LEN + 2);
        assert_eq!(bytes[0], 0x42, "command");
        assert_eq!(&bytes[2..4], &[0xBE, 0xEF], "key, high byte first");
        assert_eq!(&bytes[4..6], &[0x12, 0x34], "sequence, high byte first");
        assert_eq!(&bytes[6..8], &[0x00, 0x02], "data length");
    }

    #[test]
    fn the_checksum_differs_by_direction() {
        let raw = [0x41u8, 0x00, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0];
        let to_client = checksum(&raw, Direction::ServerToClient);
        let to_server = checksum(&raw, Direction::ClientToServer);
        assert_ne!(to_client, to_server);
        assert_eq!(
            to_server.wrapping_sub(to_client),
            HEADER_LEN as u8,
            "the difference is the packet size"
        );
    }

    #[test]
    fn a_packet_round_trips_in_each_direction() {
        for direction in [Direction::ServerToClient, Direction::ClientToServer] {
            let original = packet(Command::GetDir, b"/pub");
            let bytes = encode(&original, direction);
            assert_eq!(decode(&bytes, direction).unwrap(), original);
        }
    }

    #[test]
    fn a_packet_checksummed_one_way_is_refused_the_other() {
        let bytes = encode(&packet(Command::GetDir, b"/pub"), Direction::ClientToServer);
        let error = decode(&bytes, Direction::ServerToClient).unwrap_err();
        assert!(
            matches!(error, DecodeError::BadChecksum { .. }),
            "got {error:?}"
        );
    }

    #[test]
    fn a_corrupted_byte_is_caught() {
        let mut bytes = encode(
            &packet(Command::GetFile, b"data"),
            Direction::ServerToClient,
        );
        bytes[HEADER_LEN] ^= 0xFF;
        assert!(matches!(
            decode(&bytes, Direction::ServerToClient),
            Err(DecodeError::BadChecksum { .. })
        ));
    }

    #[test]
    fn a_short_packet_is_refused_rather_than_panicking() {
        assert_eq!(
            decode(&[0u8; 5], Direction::ServerToClient),
            Err(DecodeError::TooShort)
        );
        assert_eq!(
            decode(&[], Direction::ServerToClient),
            Err(DecodeError::TooShort)
        );
    }

    #[test]
    fn a_lying_data_length_is_refused() {
        let mut original = packet(Command::GetFile, b"four");
        original.header.data_length = 9999;
        let bytes = encode(&original, Direction::ServerToClient);
        assert!(matches!(
            decode(&bytes, Direction::ServerToClient),
            Err(DecodeError::LengthOverrun { .. })
        ));
    }

    #[test]
    fn extra_data_after_the_payload_is_kept_and_checksummed() {
        let original = Packet {
            header: Header {
                command: Command::Version.code(),
                key: 1,
                sequence: 2,
                data_length: 3,
                file_position: 2,
            },
            data: b"abc".to_vec(),
            extra: b"xy".to_vec(),
        };
        let bytes = encode(&original, Direction::ServerToClient);
        let decoded = decode(&bytes, Direction::ServerToClient).unwrap();
        assert_eq!(decoded.data, b"abc");
        assert_eq!(decoded.extra, b"xy", "extra data survives");
    }

    #[test]
    fn every_defined_command_round_trips_its_code() {
        for code in [
            0x10u8, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C,
            0x4D, 0x4E, 0x4F,
        ] {
            assert_eq!(Command::from_code(code).unwrap().code(), code);
        }
        assert_eq!(Command::from_code(0x00), None);
        assert_eq!(
            Command::from_code(0x81),
            None,
            "extended headers are reserved"
        );
    }

    fn entry(time: u32, size: u32, kind: u8, name: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&time.to_be_bytes());
        out.extend_from_slice(&size.to_be_bytes());
        out.push(kind);
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    #[test]
    fn directory_entries_parse_with_their_padding() {
        let mut block = entry(1000, 42, RDTYPE_FILE, "readme.txt");
        block.extend(entry(2000, 0, RDTYPE_DIR, "pub"));
        block.extend(entry(0, 0, RDTYPE_END, ""));

        let entries = parse_directory(&block);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            DirEntry {
                time: 1000,
                size: 42,
                kind: EntryKind::File,
                name: "readme.txt".into()
            }
        );
        assert_eq!(entries[1].kind, EntryKind::Directory);
        assert_eq!(entries[1].name, "pub");
    }

    #[test]
    fn the_end_marker_stops_the_walk() {
        let mut block = entry(1, 1, RDTYPE_FILE, "a");
        block.extend(entry(0, 0, RDTYPE_END, ""));
        block.extend(entry(2, 2, RDTYPE_FILE, "never-read"));
        assert_eq!(parse_directory(&block).len(), 1);
    }

    #[test]
    fn a_skip_marker_ends_the_block() {
        let mut block = entry(1, 1, RDTYPE_FILE, "a");
        block.extend(entry(0, 0, RDTYPE_SKIP, ""));
        assert_eq!(parse_directory(&block).len(), 1);
    }

    #[test]
    fn a_truncated_entry_stops_cleanly() {
        let mut block = entry(1, 1, RDTYPE_FILE, "a");
        block.extend_from_slice(&[0, 0, 0, 5, 0, 0]);
        assert_eq!(parse_directory(&block).len(), 1);
    }

    #[test]
    fn an_empty_block_yields_nothing() {
        assert!(parse_directory(&[]).is_empty());
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    fn entry(name: &[u8]) -> Vec<u8> {
        let mut bytes = 123u32.to_be_bytes().to_vec();
        bytes.extend_from_slice(&999u32.to_be_bytes());
        bytes.push(RDTYPE_FILE);
        bytes.extend_from_slice(name);
        bytes.push(0);
        bytes.resize(bytes.len().div_ceil(4) * 4, 0);
        bytes
    }
    #[test]
    fn bounded_directory_walk_keeps_grammar_and_checks_entries_before_copy() {
        let mut bytes = entry(b"first");
        bytes.extend(entry(b"\xff"));
        let mut end = vec![0; 12];
        end[8] = RDTYPE_END;
        bytes.extend(end);
        bytes.extend(entry(b"ignored"));
        let result = parse_directory_bounded(&bytes, 2).unwrap();
        assert!(result.finished);
        assert_eq!(result.entries, parse_directory(&bytes));
        assert_eq!(result.entries[1].name, "\u{fffd}");
        assert_eq!(
            parse_directory_bounded(&bytes, 1),
            Err(DirectoryLimitExceeded { max_entries: 1 })
        );
        let mut skip = vec![0; 12];
        skip[8] = RDTYPE_SKIP;
        skip.extend(entry(b"padding"));
        let result = parse_directory_bounded(&skip, 0).unwrap();
        assert!(result.entries.is_empty());
        assert!(!result.finished);
    }
}
