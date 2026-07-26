//! WebM (Matroska/EBML) container.
//!
//! Demux is backed by Symphonia's `mkv` reader (used from `crate::decode`). This file
//! implements a minimal **Opus muxer**: enough Matroska to wrap Opus packets into a
//! valid `.webm` with a single audio track. It is deliberately small — one audio track,
//! SimpleBlocks only, no seeking/cues — which is all the encode path needs.

use super::{Demuxer, Muxer, Packet, TrackInfo};
use crate::error::{AudioError, Result};
use crate::format::Codec;

#[derive(Default)]
pub struct WebmDemuxer;

impl Demuxer for WebmDemuxer {
    fn demux(&mut self, _input: &[u8]) -> Result<(TrackInfo, Vec<Packet>)> {
        // Demuxing currently happens inside `crate::decode` via Symphonia; a standalone
        // trait impl is only needed once the WebCodecs `demux()` path is built.
        Err(AudioError::NotImplemented("WebM demux (use crate::decode for now)"))
    }
}

#[derive(Default)]
pub struct WebmMuxer;

/// Default Opus frame duration (ms) when a packet carries no timestamp.
const DEFAULT_FRAME_MS: u64 = 20;
/// SimpleBlock timecodes are i16 relative to their cluster, so start a fresh cluster
/// before the relative value could overflow.
const CLUSTER_SPAN_MS: u64 = 30_000;

impl Muxer for WebmMuxer {
    fn mux(&mut self, track: &TrackInfo, packets: &[Packet]) -> Result<Vec<u8>> {
        if track.codec != Codec::Opus {
            return Err(AudioError::NotImplemented("WebM mux supports Opus only"));
        }

        // --- EBML header (DocType "webm") ---
        let mut header = Vec::new();
        elem_uint(&mut header, ids::EBML_VERSION, 1);
        elem_uint(&mut header, ids::EBML_READ_VERSION, 1);
        elem_uint(&mut header, ids::EBML_MAX_ID_LENGTH, 4);
        elem_uint(&mut header, ids::EBML_MAX_SIZE_LENGTH, 8);
        elem_bytes(&mut header, ids::DOC_TYPE, b"webm");
        elem_uint(&mut header, ids::DOC_TYPE_VERSION, 2);
        elem_uint(&mut header, ids::DOC_TYPE_READ_VERSION, 2);

        let mut out = Vec::new();
        elem(&mut out, ids::EBML, &header);

        // --- Segment ---
        let mut segment = Vec::new();

        // Info: 1 ms timecode scale.
        let mut info = Vec::new();
        elem_uint(&mut info, ids::TIMECODE_SCALE, 1_000_000);
        elem_bytes(&mut info, ids::MUXING_APP, b"a-audio");
        elem_bytes(&mut info, ids::WRITING_APP, b"a-audio");
        elem(&mut segment, ids::INFO, &info);

        // Tracks: one Opus audio track.
        let codec_private = if track.codec_private.is_empty() {
            opus_head(track.channels, track.sample_rate)
        } else {
            track.codec_private.clone()
        };
        let mut audio = Vec::new();
        elem_f64(&mut audio, ids::SAMPLING_FREQUENCY, f64::from(track.sample_rate));
        elem_uint(&mut audio, ids::CHANNELS, u64::from(track.channels));

        let mut entry = Vec::new();
        elem_uint(&mut entry, ids::TRACK_NUMBER, 1);
        elem_uint(&mut entry, ids::TRACK_UID, 1);
        elem_uint(&mut entry, ids::TRACK_TYPE, 2); // 2 = audio
        elem_bytes(&mut entry, ids::CODEC_ID, b"A_OPUS");
        elem_bytes(&mut entry, ids::CODEC_PRIVATE, &codec_private);
        elem(&mut entry, ids::AUDIO, &audio);

        let mut tracks = Vec::new();
        elem(&mut tracks, ids::TRACK_ENTRY, &entry);
        elem(&mut segment, ids::TRACKS, &tracks);

        // Clusters: split so every SimpleBlock's relative timecode fits in i16.
        let mut cluster: Vec<u8> = Vec::new();
        let mut cluster_base: Option<u64> = None;
        let flush = |segment: &mut Vec<u8>, cluster: &mut Vec<u8>| {
            if !cluster.is_empty() {
                elem(segment, ids::CLUSTER, cluster);
                cluster.clear();
            }
        };

        for (i, packet) in packets.iter().enumerate() {
            let ts = packet.timestamp.unwrap_or(i as u64 * DEFAULT_FRAME_MS);

            let base = match cluster_base {
                Some(b) if ts.saturating_sub(b) < CLUSTER_SPAN_MS => b,
                _ => {
                    flush(&mut segment, &mut cluster);
                    let mut c = Vec::new();
                    elem_uint(&mut c, ids::TIMECODE, ts);
                    cluster = c;
                    cluster_base = Some(ts);
                    ts
                }
            };

            let rel = (ts - base) as i16;
            simple_block(&mut cluster, 1, rel, &packet.data);
        }
        flush(&mut segment, &mut cluster);

        elem(&mut out, ids::SEGMENT, &segment);
        Ok(out)
    }
}

/// Build a 19-byte OpusHead (identification header), mapping family 0.
fn opus_head(channels: u16, input_sample_rate: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(19);
    h.extend_from_slice(b"OpusHead");
    h.push(1); // version
    h.push(channels.min(255) as u8);
    h.extend_from_slice(&0u16.to_le_bytes()); // pre-skip
    h.extend_from_slice(&input_sample_rate.to_le_bytes());
    h.extend_from_slice(&0i16.to_le_bytes()); // output gain
    h.push(0); // channel mapping family
    h
}

// --- Matroska SimpleBlock ---

fn simple_block(out: &mut Vec<u8>, track_number: u64, rel_timecode: i16, frame: &[u8]) {
    let mut body = Vec::new();
    write_vint(&mut body, track_number); // track number as EBML vint
    body.extend_from_slice(&rel_timecode.to_be_bytes());
    body.push(0x80); // flags: keyframe (every Opus frame is independent)
    body.extend_from_slice(frame);
    elem(out, ids::SIMPLE_BLOCK, &body);
}

// --- EBML primitives ---

/// Write an element: ID bytes, size as vint, then payload.
fn elem(out: &mut Vec<u8>, id: &[u8], payload: &[u8]) {
    out.extend_from_slice(id);
    write_vint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

fn elem_bytes(out: &mut Vec<u8>, id: &[u8], payload: &[u8]) {
    elem(out, id, payload);
}

fn elem_uint(out: &mut Vec<u8>, id: &[u8], value: u64) {
    elem(out, id, &uint_bytes(value));
}

fn elem_f64(out: &mut Vec<u8>, id: &[u8], value: f64) {
    elem(out, id, &value.to_bits().to_be_bytes());
}

/// Minimal big-endian encoding of an unsigned integer (at least one byte).
fn uint_bytes(value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(7);
    bytes[start..].to_vec()
}

/// Write an EBML variable-length integer (used for element sizes and track numbers).
fn write_vint(out: &mut Vec<u8>, value: u64) {
    let mut len = 1usize;
    // Each length L can represent values up to 2^(7L)-2 (all-ones is "unknown size").
    while len < 8 && value >= (1u64 << (7 * len)) - 1 {
        len += 1;
    }
    let marker = 1u64 << (7 * len);
    let v = marker | value;
    for i in (0..len).rev() {
        out.push(((v >> (8 * i)) & 0xFF) as u8);
    }
}

/// Matroska/EBML element IDs, written verbatim (each includes its own length marker).
mod ids {
    pub const EBML: &[u8] = &[0x1A, 0x45, 0xDF, 0xA3];
    pub const EBML_VERSION: &[u8] = &[0x42, 0x86];
    pub const EBML_READ_VERSION: &[u8] = &[0x42, 0xF7];
    pub const EBML_MAX_ID_LENGTH: &[u8] = &[0x42, 0xF2];
    pub const EBML_MAX_SIZE_LENGTH: &[u8] = &[0x42, 0xF3];
    pub const DOC_TYPE: &[u8] = &[0x42, 0x82];
    pub const DOC_TYPE_VERSION: &[u8] = &[0x42, 0x87];
    pub const DOC_TYPE_READ_VERSION: &[u8] = &[0x42, 0x85];

    pub const SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];

    pub const INFO: &[u8] = &[0x15, 0x49, 0xA9, 0x66];
    pub const TIMECODE_SCALE: &[u8] = &[0x2A, 0xD7, 0xB1];
    pub const MUXING_APP: &[u8] = &[0x4D, 0x80];
    pub const WRITING_APP: &[u8] = &[0x57, 0x41];

    pub const TRACKS: &[u8] = &[0x16, 0x54, 0xAE, 0x6B];
    pub const TRACK_ENTRY: &[u8] = &[0xAE];
    pub const TRACK_NUMBER: &[u8] = &[0xD7];
    pub const TRACK_UID: &[u8] = &[0x73, 0xC5];
    pub const TRACK_TYPE: &[u8] = &[0x83];
    pub const CODEC_ID: &[u8] = &[0x86];
    pub const CODEC_PRIVATE: &[u8] = &[0x63, 0xA2];
    pub const AUDIO: &[u8] = &[0xE1];
    pub const SAMPLING_FREQUENCY: &[u8] = &[0xB5];
    pub const CHANNELS: &[u8] = &[0x9F];

    pub const CLUSTER: &[u8] = &[0x1F, 0x43, 0xB6, 0x75];
    pub const TIMECODE: &[u8] = &[0xE7];
    pub const SIMPLE_BLOCK: &[u8] = &[0xA3];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vint_encodes_known_sizes() {
        let mut b = Vec::new();
        write_vint(&mut b, 1);
        assert_eq!(b, vec![0x81]); // 1-byte: marker 0x80 | 1

        b.clear();
        write_vint(&mut b, 127);
        assert_eq!(b, vec![0x40, 0x7F]); // 127 needs 2 bytes (126 is max for 1-byte)

        b.clear();
        write_vint(&mut b, 200);
        assert_eq!(b, vec![0x40, 0xC8]);
    }

    #[test]
    fn uint_bytes_is_minimal() {
        assert_eq!(uint_bytes(0), vec![0]);
        assert_eq!(uint_bytes(255), vec![255]);
        assert_eq!(uint_bytes(256), vec![1, 0]);
        assert_eq!(uint_bytes(1_000_000), vec![0x0F, 0x42, 0x40]);
    }

    /// Extract Opus packets + OpusHead from a real WebM using Symphonia's demuxer.
    fn demux_opus(input: &[u8]) -> (u16, Vec<u8>, Vec<Packet>) {
        use std::io::Cursor;
        use symphonia::core::codecs::CODEC_TYPE_OPUS;
        use symphonia::core::formats::FormatOptions;
        use symphonia::core::io::MediaSourceStream;
        use symphonia::core::meta::MetadataOptions;
        use symphonia::core::probe::Hint;

        let mss = MediaSourceStream::new(Box::new(Cursor::new(input.to_vec())), Default::default());
        let mut format = symphonia::default::get_probe()
            .format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default())
            .unwrap()
            .format;

        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec == CODEC_TYPE_OPUS)
            .expect("fixture has an Opus track");
        let track_id = track.id;
        let channels = track.codec_params.channels.map_or(2, |c| c.count()) as u16;
        let head = track
            .codec_params
            .extra_data
            .as_ref()
            .map_or_else(Vec::new, |d| d.to_vec());

        let mut packets = Vec::new();
        while let Ok(p) = format.next_packet() {
            if p.track_id() == track_id {
                packets.push(Packet { data: p.buf().to_vec(), timestamp: None });
            }
        }
        (channels, head, packets)
    }

    /// Full encode-side round trip: real Opus packets -> our WebM muxer -> our decoder.
    /// Proves the muxed container is valid enough for a decoder to recover the audio.
    #[test]
    fn remux_opus_roundtrips_through_decoder() {
        let input = include_bytes!("../../tests/fixtures/tone.opus.webm");
        let (channels, head, packets) = demux_opus(input);
        assert!(!packets.is_empty(), "no packets demuxed");

        let track = TrackInfo {
            codec: Codec::Opus,
            sample_rate: 48_000,
            channels,
            codec_private: head,
        };
        let webm = WebmMuxer::default().mux(&track, &packets).expect("mux");

        // Must be a valid WebM (EBML magic) and decode to sane, non-silent PCM.
        assert_eq!(&webm[0..4], &[0x1A, 0x45, 0xDF, 0xA3], "EBML magic");
        let audio = crate::decode::decode(&webm).expect("decode remuxed webm");
        assert_eq!(audio.sample_rate, 48_000);
        assert_eq!(audio.channels, channels);
        assert!(audio.frames() > 24_000, "too few frames: {}", audio.frames());
        let peak = audio.samples.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.01, "remuxed audio is silent (peak {peak})");
    }
}
