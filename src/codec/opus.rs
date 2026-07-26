//! Opus codec (WebM's default audio codec).
//!
//! Pure-Rust Opus support is the weakest link: Symphonia does not decode Opus,
//! and pure-Rust Opus encoders are immature. See CLAUDE.md "Codec landscape"
//! before committing a dependency here.

use super::{Decoder, Encoder};
use crate::container::Packet;
use crate::error::{AudioError, Result};
use crate::pcm::AudioBuffer;

#[derive(Default)]
pub struct OpusCodec;

impl Decoder for OpusCodec {
    fn decode(&mut self, _codec_private: &[u8], _packets: &[Packet]) -> Result<AudioBuffer> {
        Err(AudioError::NotImplemented("Opus decode"))
    }
}

impl Encoder for OpusCodec {
    fn encode(&mut self, _pcm: &AudioBuffer) -> Result<(Vec<u8>, Vec<Packet>)> {
        Err(AudioError::NotImplemented("Opus encode"))
    }
}
