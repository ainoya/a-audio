//! Format enums shared across the container and codec layers.

/// A container + codec pairing the library can target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// Matroska-based WebM.
    WebM,
    /// ISO Base Media File Format (`.m4a`).
    M4a,
}

/// Audio codec carried inside a [`Container`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Opus,
    Vorbis,
    Aac,
}

impl Container {
    /// Best-effort container sniff from the leading bytes of a stream.
    ///
    /// - WebM/Matroska starts with the EBML magic `1A 45 DF A3`.
    /// - ISO-BMFF has an `ftyp` box at offset 4.
    pub fn sniff(bytes: &[u8]) -> Option<Container> {
        if bytes.len() >= 4 && bytes[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
            return Some(Container::WebM);
        }
        if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
            return Some(Container::M4a);
        }
        None
    }

    /// The codec conventionally used when encoding into this container.
    pub fn default_codec(self) -> Codec {
        match self {
            Container::WebM => Codec::Opus,
            Container::M4a => Codec::Aac,
        }
    }
}
