//! Container layer: demuxing (splitting a file into coded audio packets) and
//! muxing (wrapping coded packets back into a file). This layer is codec-agnostic
//! — it moves opaque packets, it does not decode samples.

pub mod mp4;
pub mod webm;

use crate::error::Result;
use crate::format::Codec;

/// One coded audio packet extracted from a container.
pub struct Packet {
    pub data: Vec<u8>,
    /// Presentation timestamp in the container's timebase, when known.
    pub timestamp: Option<u64>,
}

/// Metadata a demuxer reports about the audio track it found.
pub struct TrackInfo {
    pub codec: Codec,
    pub sample_rate: u32,
    pub channels: u16,
    /// Codec-private setup data (e.g. Opus head, AAC AudioSpecificConfig).
    pub codec_private: Vec<u8>,
}

/// Split a container into its audio track info and coded packets.
pub trait Demuxer {
    fn demux(&mut self, input: &[u8]) -> Result<(TrackInfo, Vec<Packet>)>;
}

/// Wrap coded packets into a container.
pub trait Muxer {
    fn mux(&mut self, track: &TrackInfo, packets: &[Packet]) -> Result<Vec<u8>>;
}
