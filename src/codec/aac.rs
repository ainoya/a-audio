//! AAC codec (M4A's default audio codec).
//!
//! Decode (AAC-LC) is available through Symphonia's `aac` feature. Encode has no
//! mature pure-Rust implementation — see CLAUDE.md "Codec landscape".

use super::{Decoder, Encoder};
use crate::container::Packet;
use crate::error::{AudioError, Result};
use crate::pcm::AudioBuffer;

#[derive(Default)]
pub struct AacCodec;

impl Decoder for AacCodec {
    fn decode(&mut self, _codec_private: &[u8], _packets: &[Packet]) -> Result<AudioBuffer> {
        Err(AudioError::NotImplemented("AAC decode (wire up Symphonia)"))
    }
}

impl Encoder for AacCodec {
    fn encode(&mut self, _pcm: &AudioBuffer) -> Result<(Vec<u8>, Vec<Packet>)> {
        Err(AudioError::NotImplemented("AAC encode"))
    }
}
