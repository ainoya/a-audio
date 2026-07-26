//! Vorbis codec (alternative WebM audio codec).
//!
//! Decode is available through Symphonia's `vorbis` feature. Encode has no
//! mature pure-Rust implementation — see CLAUDE.md "Codec landscape".

use super::{Decoder, Encoder};
use crate::container::Packet;
use crate::error::{AudioError, Result};
use crate::pcm::AudioBuffer;

#[derive(Default)]
pub struct VorbisCodec;

impl Decoder for VorbisCodec {
    fn decode(&mut self, _codec_private: &[u8], _packets: &[Packet]) -> Result<AudioBuffer> {
        Err(AudioError::NotImplemented("Vorbis decode (wire up Symphonia)"))
    }
}

impl Encoder for VorbisCodec {
    fn encode(&mut self, _pcm: &AudioBuffer) -> Result<(Vec<u8>, Vec<Packet>)> {
        Err(AudioError::NotImplemented("Vorbis encode"))
    }
}
