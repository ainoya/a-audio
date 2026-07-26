//! In-WASM decode engine.
//!
//! Symphonia couples demux and decode into one pass, so the full "bytes ->
//! AudioBuffer" pipeline lives here at the pipeline layer (see the layering note in
//! `lib.rs`), rather than being split across the `container`/`codec` traits. Those
//! traits remain the abstraction for the WebCodecs-delegation path.
//!
//! Codec routing:
//! - **Opus** — Symphonia has no Opus decoder, so we use its MKV reader purely to demux
//!   packets and decode them with the pure-Rust `opus-decoder` crate.
//! - **Vorbis** — decoded by Symphonia directly.
//! - **AAC** — disabled by default. Enable the `aac-decoder` Cargo feature to decode it
//!   in-WASM, or use `demux()` and a platform codec such as WebCodecs.

use std::io::Cursor;

use symphonia::core::audio::SampleBuffer;
#[cfg(not(feature = "aac-decoder"))]
use symphonia::core::codecs::CODEC_TYPE_AAC;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL, CODEC_TYPE_OPUS};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[cfg(not(target_arch = "wasm32"))]
use opus_decoder::OpusDecoder;

use crate::error::{AudioError, Result};
use crate::pcm::AudioBuffer;

/// Opus always decodes to 48 kHz regardless of the capture rate.
const OPUS_RATE: u32 = 48_000;

/// Decode a complete WebM/M4A byte buffer into interleaved f32 PCM.
pub fn decode(input: &[u8]) -> Result<AudioBuffer> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(input.to_vec())), Default::default());

    let probed = symphonia::default::get_probe()
        .format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| AudioError::Container(format!("probe failed: {e}")))?;

    let mut format = probed.format;

    // Pick the first real audio track, then release the borrow on `format` by cloning
    // the params we need (the decode loops below borrow `format` mutably).
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| AudioError::Container("no decodable audio track".into()))?;
    let track_id = track.id;
    let codec_params = track.codec_params.clone();

    if codec_params.codec == CODEC_TYPE_OPUS {
        let channels = codec_params
            .channels
            .map(|c| c.count())
            .filter(|&n| n > 0)
            .unwrap_or(2);
        return decode_opus(format.as_mut(), track_id, channels);
    }

    #[cfg(not(feature = "aac-decoder"))]
    if codec_params.codec == CODEC_TYPE_AAC {
        return Err(AudioError::NotImplemented(
            "AAC decoding is not enabled; use demux() with a platform codec or rebuild with the `aac-decoder` feature",
        ));
    }

    // Symphonia-native codecs (Vorbis, and AAC when explicitly enabled).
    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|e| AudioError::Codec(format!("no decoder for track: {e}")))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut sample_rate = 0u32;
    let mut channels = 0u16;

    loop {
        let packet = match next_packet(format.as_mut())? {
            Some(p) => p,
            None => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                sample_rate = spec.rate;
                channels = spec.channels.count() as u16;
                let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                samples.extend_from_slice(buf.samples());
            }
            // A recoverable decode hiccup: skip this packet, keep going.
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(AudioError::Codec(format!("decode: {e}"))),
        }
    }

    finish(sample_rate, channels, samples)
}

/// Demux Opus packets via Symphonia and decode them with the pure-Rust decoder
/// (host builds; `cargo test`). The wasm32 build uses the faster in-module libopus.
#[cfg(not(target_arch = "wasm32"))]
fn decode_opus(format: &mut dyn FormatReader, track_id: u32, channels: usize) -> Result<AudioBuffer> {
    let mut dec = OpusDecoder::new(OPUS_RATE, channels)
        .map_err(|e| AudioError::Codec(format!("opus init: {e}")))?;

    let mut scratch = vec![0f32; dec.max_frame_size_per_channel() * channels];
    let mut samples: Vec<f32> = Vec::new();

    loop {
        let packet = match next_packet(format)? {
            Some(p) => p,
            None => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let per_channel = dec
            .decode_float(packet.buf(), &mut scratch, false)
            .map_err(|e| AudioError::Codec(format!("opus decode: {e}")))?;
        samples.extend_from_slice(&scratch[..per_channel * channels]);
    }

    finish(OPUS_RATE, channels as u16, samples)
}

/// Demux Opus packets via Symphonia and decode them with in-module libopus. This is
/// the fast path (~100-200× the pure-Rust decoder) and, because libopus now shares
/// the crate's linear memory, the PCM never crosses a module boundary. See `opus_ffi`.
#[cfg(target_arch = "wasm32")]
fn decode_opus(format: &mut dyn FormatReader, track_id: u32, channels: usize) -> Result<AudioBuffer> {
    use crate::opus_ffi::{Decoder, MAX_FRAME_PER_CHANNEL};

    let mut dec = Decoder::new(OPUS_RATE, channels)?;
    let mut scratch = vec![0f32; MAX_FRAME_PER_CHANNEL * channels];
    let mut samples: Vec<f32> = Vec::new();

    loop {
        let packet = match next_packet(format)? {
            Some(p) => p,
            None => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let per_channel = dec.decode(packet.buf(), &mut scratch)?;
        samples.extend_from_slice(&scratch[..per_channel * channels]);
    }

    finish(OPUS_RATE, channels as u16, samples)
}

/// `next_packet`, mapping Symphonia's end-of-stream sentinel to `None`.
fn next_packet(format: &mut dyn FormatReader) -> Result<Option<symphonia::core::formats::Packet>> {
    match format.next_packet() {
        Ok(p) => Ok(Some(p)),
        Err(SymphoniaError::IoError(ref e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            Ok(None)
        }
        Err(e) => Err(AudioError::Container(format!("read packet: {e}"))),
    }
}

fn finish(sample_rate: u32, channels: u16, samples: Vec<f32>) -> Result<AudioBuffer> {
    if sample_rate == 0 || channels == 0 || samples.is_empty() {
        return Err(AudioError::Codec("stream produced no audio".into()));
    }
    Ok(AudioBuffer::new(sample_rate, channels, samples))
}
