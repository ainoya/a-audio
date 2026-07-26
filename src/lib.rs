//! a-audio — WebM/M4A audio encode & decode, compiled to WebAssembly.
//!
//! ## Layers (bottom to top)
//! - [`format`]   — `Container` / `Codec` enums and format sniffing.
//! - [`container`] — demux/mux: move opaque coded packets in and out of files.
//! - [`codec`]    — decode/encode: convert coded packets <-> [`pcm::AudioBuffer`].
//! - [`pipeline`] (this file) — glues the two, exposed to JS via wasm-bindgen.
//!
//! ## Two paths (see CLAUDE.md "Codec strategy")
//! - **In-WASM path** — royalty-free codecs (Opus/Vorbis) decode/encode entirely here:
//!     Decode:  bytes -> Demuxer -> packets -> Decoder -> AudioBuffer (interleaved f32)
//!     Encode:  AudioBuffer -> Encoder -> packets -> Muxer -> bytes
//! - **WebCodecs-delegation path** — for patent-encumbered codecs (AAC), this crate does
//!   only the container work and hands coded packets to the platform's WebCodecs codec:
//!     Decode:  bytes -> `demux()` -> {config, packets} -> [JS: WebCodecs AudioDecoder]
//!     Encode:  [JS: WebCodecs AudioEncoder] -> {config, packets} -> `mux()` -> bytes
//!   This keeps patented codec code out of the library entirely.

pub mod audio;
pub mod codec;
pub mod container;
pub mod decode;
pub mod demux;
pub mod error;
pub mod format;
// libopus FFI + C-runtime shims — only exists in the wasm32 build (build.rs compiles
// libopus there); host builds decode Opus with the pure-Rust `opus-decoder` crate.
#[cfg(target_arch = "wasm32")]
pub mod opus_ffi;
pub mod pcm;
pub mod vad;

use wasm_bindgen::prelude::*;

use error::{AudioError, Result};
use format::Container;

/// Call once from JS after instantiation to route Rust panics to `console.error`.
#[wasm_bindgen(start)]
pub fn init() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}

/// Current wasm linear-memory size in bytes. Linear memory only grows, so this is the
/// high-water mark for this instance — used by the benchmark to report the WASM footprint.
#[wasm_bindgen(js_name = wasmMemoryBytes)]
pub fn wasm_memory_bytes() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        core::arch::wasm32::memory_size(0) as f64 * 65_536.0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0.0
    }
}

/// Decoded audio handed back to JS. Getters copy into JS-owned typed arrays.
#[wasm_bindgen]
pub struct DecodedAudio {
    sample_rate: u32,
    channels: u16,
    samples: Vec<f32>,
}

#[wasm_bindgen]
impl DecodedAudio {
    #[wasm_bindgen(getter, js_name = sampleRate)]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[wasm_bindgen(getter)]
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Interleaved f32 samples (L,R,L,R,... for stereo).
    #[wasm_bindgen(getter)]
    pub fn samples(&self) -> Vec<f32> {
        self.samples.clone()
    }
}

/// Decode a WebM or M4A byte buffer into PCM. The container is auto-detected.
#[wasm_bindgen]
pub fn decode(input: &[u8]) -> std::result::Result<DecodedAudio, JsValue> {
    let buf = decode_inner(input)?;
    Ok(DecodedAudio {
        sample_rate: buf.sample_rate,
        channels: buf.channels,
        samples: buf.samples,
    })
}

/// Encode interleaved f32 PCM into the target container (`"webm"` or `"m4a"`),
/// using that container's default codec.
#[wasm_bindgen]
pub fn encode(
    samples: &[f32],
    sample_rate: u32,
    channels: u16,
    format: &str,
) -> std::result::Result<Vec<u8>, JsValue> {
    let container = match format {
        "webm" => Container::WebM,
        "m4a" | "mp4" => Container::M4a,
        other => return Err(AudioError::UnsupportedFormat(other.to_string()).into()),
    };
    let pcm = pcm::AudioBuffer::new(sample_rate, channels, samples.to_vec());
    Ok(encode_inner(&pcm, container)?)
}

/// Speech-only PCM plus timing, returned by [`vad_trim`].
#[wasm_bindgen]
pub struct VadTrimmed {
    sample_rate: u32,
    channels: u16,
    samples: Vec<f32>,
    input_duration_sec: f64,
}

#[wasm_bindgen]
impl VadTrimmed {
    #[wasm_bindgen(getter, js_name = sampleRate)]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    #[wasm_bindgen(getter)]
    pub fn channels(&self) -> u16 {
        self.channels
    }
    /// Interleaved f32 speech PCM (silence removed).
    #[wasm_bindgen(getter)]
    pub fn samples(&self) -> Vec<f32> {
        self.samples.clone()
    }
    #[wasm_bindgen(getter, js_name = inputDurationSec)]
    pub fn input_duration_sec(&self) -> f64 {
        self.input_duration_sec
    }
    #[wasm_bindgen(getter, js_name = outputDurationSec)]
    pub fn output_duration_sec(&self) -> f64 {
        if self.channels == 0 {
            return 0.0;
        }
        (self.samples.len() / self.channels as usize) as f64 / self.sample_rate as f64
    }
}

/// Decode a WebM/M4A buffer, run Silero VAD, and return **speech-only** PCM (silence
/// removed) at the original sample rate/channels. The heavy work — decode, resample,
/// inference, splice — all happens in wasm linear memory; only the (smaller) speech PCM
/// crosses to JS.
///
/// The VAD segmentation is tunable; any `None` falls back to Silero's default
/// (`threshold` 0.5, `minSpeechMs` 250, `minSilenceMs` 100, `speechPadMs` 30).
#[wasm_bindgen(js_name = vadTrim)]
pub fn vad_trim(
    input: &[u8],
    threshold: Option<f32>,
    min_speech_ms: Option<f32>,
    min_silence_ms: Option<f32>,
    speech_pad_ms: Option<f32>,
) -> std::result::Result<VadTrimmed, JsValue> {
    let opts = vad_opts(threshold, min_speech_ms, min_silence_ms, speech_pad_ms);
    let (speech, input_duration_sec) = vad_trim_inner(input, &opts)?;
    Ok(VadTrimmed {
        sample_rate: speech.sample_rate,
        channels: speech.channels,
        samples: speech.samples,
        input_duration_sec,
    })
}

/// A speech-only WebM file plus timing, returned by [`vad_trim_webm`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub struct VadWebm {
    data: Vec<u8>,
    input_duration_sec: f64,
    output_duration_sec: f64,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl VadWebm {
    /// The speech-only WebM/Opus file bytes.
    #[wasm_bindgen(getter)]
    pub fn data(&self) -> Vec<u8> {
        self.data.clone()
    }
    #[wasm_bindgen(getter, js_name = inputDurationSec)]
    pub fn input_duration_sec(&self) -> f64 {
        self.input_duration_sec
    }
    #[wasm_bindgen(getter, js_name = outputDurationSec)]
    pub fn output_duration_sec(&self) -> f64 {
        self.output_duration_sec
    }
}

/// The whole WebM → VAD → WebM pipeline in a single wasm call: decode, resample,
/// Silero VAD, splice, and re-encode all happen in this module's linear memory, so the
/// PCM never crosses to JS at all (input WebM bytes in, speech-only WebM bytes out).
/// This is the low-memory path the Docker service uses.
///
/// VAD segmentation is tunable (same params/defaults as [`vad_trim`]); `bitrate` is the
/// output Opus bitrate in bits/sec (defaults to 96 kbps).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(js_name = vadTrimWebm)]
pub fn vad_trim_webm(
    input: &[u8],
    threshold: Option<f32>,
    min_speech_ms: Option<f32>,
    min_silence_ms: Option<f32>,
    speech_pad_ms: Option<f32>,
    bitrate: Option<i32>,
) -> std::result::Result<VadWebm, JsValue> {
    let opts = vad_opts(threshold, min_speech_ms, min_silence_ms, speech_pad_ms);
    let (speech, input_duration_sec) = vad_trim_inner(input, &opts)?;
    let output_duration_sec = speech.frames() as f64 / speech.sample_rate as f64;
    let data = encode_opus_webm_inner(
        &speech.samples,
        speech.channels,
        speech.sample_rate,
        bitrate.unwrap_or(DEFAULT_BITRATE),
    )?;
    Ok(VadWebm { data, input_duration_sec, output_duration_sec })
}

// --- WebCodecs-delegation path (containers here; codec runs in the platform) ---

/// One coded audio packet plus its presentation timestamp in microseconds,
/// laid out to map directly onto a WebCodecs `EncodedAudioChunk`.
#[wasm_bindgen]
pub struct EncodedPacket {
    data: Vec<u8>,
    timestamp_us: f64,
}

#[wasm_bindgen]
impl EncodedPacket {
    #[wasm_bindgen(getter)]
    pub fn data(&self) -> Vec<u8> {
        self.data.clone()
    }

    /// Maps to `EncodedAudioChunk.timestamp` (microseconds).
    #[wasm_bindgen(getter, js_name = timestampUs)]
    pub fn timestamp_us(&self) -> f64 {
        self.timestamp_us
    }
}

/// Result of demuxing: everything JS needs to `configure()` a WebCodecs
/// `AudioDecoder` and feed it, without this crate touching a patented codec.
#[wasm_bindgen]
pub struct DemuxResult {
    /// WebCodecs codec string, e.g. `"mp4a.40.2"` (AAC-LC) or `"opus"`.
    codec: String,
    sample_rate: u32,
    channels: u16,
    /// Codec-private setup bytes -> WebCodecs `AudioDecoderConfig.description`.
    description: Vec<u8>,
    packets: Vec<EncodedPacket>,
}

#[wasm_bindgen]
impl DemuxResult {
    #[wasm_bindgen(getter)]
    pub fn codec(&self) -> String {
        self.codec.clone()
    }
    #[wasm_bindgen(getter, js_name = sampleRate)]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    #[wasm_bindgen(getter)]
    pub fn channels(&self) -> u16 {
        self.channels
    }
    #[wasm_bindgen(getter)]
    pub fn description(&self) -> Vec<u8> {
        self.description.clone()
    }
    /// Transfers ownership of the packets to JS (consumes the result).
    #[wasm_bindgen(js_name = takePackets)]
    pub fn take_packets(mut self) -> Vec<EncodedPacket> {
        std::mem::take(&mut self.packets)
    }
}

/// Split a WebM/M4A file into a WebCodecs-ready config plus coded packets.
/// Pair with a WebCodecs `AudioDecoder` for patented codecs (e.g. AAC).
#[wasm_bindgen]
pub fn demux(input: &[u8]) -> std::result::Result<DemuxResult, JsValue> {
    let d = demux::demux(input)?;
    Ok(DemuxResult {
        codec: d.codec,
        sample_rate: d.sample_rate,
        channels: d.channels,
        description: d.codec_private,
        packets: d
            .packets
            .into_iter()
            .map(|p| EncodedPacket { data: p.data, timestamp_us: p.timestamp_us })
            .collect(),
    })
}

/// Wrap WebCodecs-encoded packets back into a WebM/M4A file.
#[wasm_bindgen]
pub fn mux(_format: &str) -> std::result::Result<Vec<u8>, JsValue> {
    Err(AudioError::NotImplemented("mux (WebCodecs path)").into())
}

/// Mux Opus frames into a WebM file (pure Rust).
///
/// Frames are passed flattened: frame `i` is the next `frame_lengths[i]` bytes of
/// `frames`. This avoids marshalling a nested array across the wasm boundary. Frame
/// timing defaults to 20 ms spacing. Intended to receive frames from the bundled
/// libopus-WASM encoder (see CLAUDE.md "Encode: WebM/Opus"), so the codec runs in
/// libopus while the container work stays here in pure Rust.
#[wasm_bindgen(js_name = muxOpusWebm)]
pub fn mux_opus_webm(
    frames: &[u8],
    frame_lengths: &[u32],
    channels: u16,
    sample_rate: u32,
) -> std::result::Result<Vec<u8>, JsValue> {
    Ok(mux_opus_webm_inner(frames, frame_lengths, channels, sample_rate)?)
}

/// Default Opus bitrate (bits/sec) for the encode entry points.
#[cfg(target_arch = "wasm32")]
const DEFAULT_BITRATE: i32 = 96_000;

/// Encode interleaved f32 PCM to a WebM/Opus file **entirely in this module**: libopus
/// (compiled in by build.rs) does the codec, the pure-Rust muxer does the container, and
/// because they share one linear memory the PCM never crosses a module boundary. This
/// replaces the old two-module glue (libopus-emscripten + JS + `muxOpusWebm`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(js_name = encodeOpusWebm)]
pub fn encode_opus_webm(
    pcm: &[f32],
    channels: u16,
    sample_rate: u32,
    bitrate: Option<i32>,
) -> std::result::Result<Vec<u8>, JsValue> {
    Ok(encode_opus_webm_inner(pcm, channels, sample_rate, bitrate.unwrap_or(DEFAULT_BITRATE))?)
}

#[cfg(target_arch = "wasm32")]
fn encode_opus_webm_inner(
    pcm: &[f32],
    channels: u16,
    sample_rate: u32,
    bitrate: i32,
) -> Result<Vec<u8>> {
    use container::{Muxer, Packet, TrackInfo};

    const FRAME_MS: u32 = 20; // Opus frame duration; common default.
    const MAX_PACKET: usize = 4000; // generous upper bound for one Opus packet.

    let ch = channels.max(1) as usize;
    let frame_size = (sample_rate * FRAME_MS / 1000) as usize; // samples per channel
    let floats_per_frame = frame_size * ch;
    if floats_per_frame == 0 {
        return Err(AudioError::Codec("invalid encode params".into()));
    }

    let mut enc = opus_ffi::Encoder::new(sample_rate, ch, bitrate)?;
    let mut frame = vec![0f32; floats_per_frame];
    let mut out = vec![0u8; MAX_PACKET];
    let mut packets = Vec::new();

    let mut off = 0usize;
    while off < pcm.len() {
        let end = (off + floats_per_frame).min(pcm.len());
        let n = end - off;
        frame[..n].copy_from_slice(&pcm[off..end]);
        // Zero-pad the final partial frame (Opus requires an exact frame size).
        frame[n..].iter_mut().for_each(|x| *x = 0.0);
        let bytes = enc.encode(&frame, frame_size, &mut out)?;
        packets.push(Packet { data: out[..bytes].to_vec(), timestamp: None });
        off += floats_per_frame;
    }

    let track = TrackInfo {
        codec: format::Codec::Opus,
        sample_rate,
        channels,
        codec_private: Vec::new(), // muxer synthesizes an OpusHead
    };
    container::webm::WebmMuxer::default().mux(&track, &packets)
}

// --- Rust-side entry points (host-testable, no JsValue) ---

fn decode_inner(input: &[u8]) -> Result<pcm::AudioBuffer> {
    // Reject clearly-unknown input early with a precise error; otherwise hand off to
    // the Symphonia-backed engine (which does its own, more thorough probing).
    if Container::sniff(input).is_none() {
        return Err(AudioError::UnsupportedFormat("could not sniff container".into()));
    }
    decode::decode(input)
}

fn encode_inner(pcm: &pcm::AudioBuffer, container: Container) -> Result<Vec<u8>> {
    match container {
        // WebM/Opus: encode with in-module libopus + the pure-Rust muxer (wasm32 only —
        // the host build has no libopus, so this path is unavailable there).
        #[cfg(target_arch = "wasm32")]
        Container::WebM => encode_opus_webm_inner(
            &pcm.samples,
            pcm.channels,
            pcm.sample_rate,
            DEFAULT_BITRATE,
        ),
        _ => {
            let _ = pcm;
            Err(AudioError::NotImplemented("encode pipeline"))
        }
    }
}

fn vad_trim_inner(input: &[u8], opts: &vad::VadOptions) -> Result<(pcm::AudioBuffer, f64)> {
    let decoded = decode_inner(input)?;
    let input_duration_sec = decoded.frames() as f64 / decoded.sample_rate as f64;

    // VAD needs 16 kHz mono; detect speech there, then splice from the original PCM.
    let mono = audio::downmix_mono(&decoded.samples, decoded.channels);
    let mono16k = audio::resample_linear(&mono, decoded.sample_rate, vad::VAD_RATE);
    let segments = vad::speech_segments(&mono16k, opts)?;

    let speech = audio::splice_segments(
        &decoded.samples,
        decoded.channels,
        decoded.sample_rate,
        &segments,
    );
    Ok((pcm::AudioBuffer::new(decoded.sample_rate, decoded.channels, speech), input_duration_sec))
}

/// Build [`vad::VadOptions`] from optional overrides, falling back to Silero's defaults
/// for any that are `None`. Shared by the `vadTrim` / `vadTrimWebm` entry points.
fn vad_opts(
    threshold: Option<f32>,
    min_speech_ms: Option<f32>,
    min_silence_ms: Option<f32>,
    speech_pad_ms: Option<f32>,
) -> vad::VadOptions {
    let d = vad::VadOptions::default();
    vad::VadOptions {
        threshold: threshold.unwrap_or(d.threshold),
        min_speech_ms: min_speech_ms.unwrap_or(d.min_speech_ms),
        min_silence_ms: min_silence_ms.unwrap_or(d.min_silence_ms),
        speech_pad_ms: speech_pad_ms.unwrap_or(d.speech_pad_ms),
    }
}

fn mux_opus_webm_inner(
    frames: &[u8],
    frame_lengths: &[u32],
    channels: u16,
    sample_rate: u32,
) -> Result<Vec<u8>> {
    use container::{Muxer, Packet, TrackInfo};

    let mut packets = Vec::with_capacity(frame_lengths.len());
    let mut offset = 0usize;
    for &len in frame_lengths {
        let len = len as usize;
        let end = offset
            .checked_add(len)
            .filter(|&e| e <= frames.len())
            .ok_or_else(|| AudioError::Container("frame_lengths exceed frames buffer".into()))?;
        packets.push(Packet { data: frames[offset..end].to_vec(), timestamp: None });
        offset = end;
    }

    let track = TrackInfo {
        codec: format::Codec::Opus,
        sample_rate,
        channels,
        codec_private: Vec::new(), // muxer synthesizes an OpusHead
    };
    container::webm::WebmMuxer::default().mux(&track, &packets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mux_opus_webm_rejects_bad_lengths() {
        // frame_lengths claim more bytes than provided.
        let err = mux_opus_webm_inner(&[0u8; 4], &[10], 2, 48_000);
        assert!(matches!(err, Err(AudioError::Container(_))));
    }

    #[test]
    fn mux_opus_webm_produces_valid_ebml() {
        // Two tiny dummy frames -> structurally valid WebM (EBML magic + non-empty).
        let frames = [1u8, 2, 3, 4, 5];
        let webm = mux_opus_webm_inner(&frames, &[2, 3], 2, 48_000).expect("mux");
        assert_eq!(&webm[0..4], &[0x1A, 0x45, 0xDF, 0xA3]);
    }

    #[test]
    fn vad_trim_keeps_speech_drops_silence() {
        // Fixture: 1s silence + ~6s speech + 1s silence.
        let input = include_bytes!("../tests/fixtures/speech.padded.webm");
        let full = decode_inner(input).expect("decode");
        let (trimmed, input_dur) =
            vad_trim_inner(input, &vad::VadOptions::default()).expect("vad trim");

        assert!(input_dur > 7.0, "input duration {input_dur}");
        assert_eq!(trimmed.sample_rate, full.sample_rate);
        assert_eq!(trimmed.channels, full.channels);
        assert!(trimmed.frames() > 0, "trimmed everything");
        // ~2s of silence removed from ~8s.
        assert!(
            trimmed.frames() + full.sample_rate as usize / 2 < full.frames(),
            "silence not trimmed: {} vs {}",
            trimmed.frames(),
            full.frames()
        );
        let peak = trimmed.samples.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.01, "trimmed audio is silent");
    }

    #[test]
    fn sniff_rejects_unknown() {
        assert!(matches!(
            decode_inner(&[0, 1, 2, 3]),
            Err(AudioError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn sniff_passes_webm_magic_to_engine() {
        // Valid EBML magic but truncated garbage: sniff accepts it, then the decode
        // engine rejects it as a container error (NOT UnsupportedFormat).
        let input = [0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0, 0];
        assert!(matches!(decode_inner(&input), Err(AudioError::Container(_))));
    }
}
