//! The neutral interchange representation that sits between containers/codecs
//! and the JS caller. Decoders produce it; encoders consume it.

/// Decoded audio as 32-bit float samples.
///
/// Samples are **interleaved** (L,R,L,R,... for stereo). This matches the layout
/// the Web Audio API expects when copied into an `AudioBuffer`, minimizing work
/// on the JS side.
#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl AudioBuffer {
    pub fn new(sample_rate: u32, channels: u16, samples: Vec<f32>) -> Self {
        Self { sample_rate, channels, samples }
    }

    /// Number of frames (samples per channel).
    pub fn frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / self.channels as usize
        }
    }
}
