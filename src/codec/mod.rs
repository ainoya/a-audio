//! Codec layer: turns coded packets into PCM ([`Decoder`]) and PCM back into
//! coded packets ([`Encoder`]). Containers are handled one layer up.

pub mod aac;
pub mod opus;
pub mod vorbis;

use crate::container::Packet;
use crate::error::Result;
use crate::pcm::AudioBuffer;

/// Decode coded packets from one track into interleaved f32 PCM.
pub trait Decoder {
    /// `codec_private` is the setup data reported by the demuxer (see `TrackInfo`).
    fn decode(&mut self, codec_private: &[u8], packets: &[Packet]) -> Result<AudioBuffer>;
}

/// Encode PCM into coded packets ready to be muxed into a container.
pub trait Encoder {
    /// Returns codec-private setup data plus the encoded packets.
    fn encode(&mut self, pcm: &AudioBuffer) -> Result<(Vec<u8>, Vec<Packet>)>;
}
