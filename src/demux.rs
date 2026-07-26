//! Container demux: WebM/M4A bytes -> coded audio packets + config, without decoding.
//!
//! Feeds two consumers (codec runs elsewhere): the WebCodecs-delegation path, and the
//! fast libopus decode path (demux here, decode in the libopus WASM module).

use std::io::Cursor;

use symphonia::core::codecs::{CodecType, CODEC_TYPE_NULL, CODEC_TYPE_OPUS};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::error::{AudioError, Result};

/// A coded packet: its bytes and presentation timestamp in microseconds (when known).
pub struct DemuxedPacket {
    pub data: Vec<u8>,
    pub timestamp_us: f64,
}

/// Demuxed track config + packets.
pub struct Demuxed {
    /// WebCodecs codec string, e.g. `"opus"` or `"mp4a.40.2"`.
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// Codec-private setup bytes (OpusHead / AAC AudioSpecificConfig).
    pub codec_private: Vec<u8>,
    pub packets: Vec<DemuxedPacket>,
}

fn codec_string(codec: CodecType, sample_rate: u32) -> String {
    match codec {
        CODEC_TYPE_OPUS => "opus".to_string(),
        // AAC-LC WebCodecs string; sample_rate not encoded here (config carries it).
        _ if codec == symphonia::core::codecs::CODEC_TYPE_AAC => "mp4a.40.2".to_string(),
        _ => format!("unknown({sample_rate})"),
    }
}

pub fn demux(input: &[u8]) -> Result<Demuxed> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(input.to_vec())), Default::default());
    let probed = symphonia::default::get_probe()
        .format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| AudioError::Container(format!("probe failed: {e}")))?;
    let mut format = probed.format;

    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| AudioError::Container("no audio track".into()))?;
    let track_id = track.id;
    let codec = track.codec_params.codec;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(48_000);
    let channels = track.codec_params.channels.map_or(0, |c| c.count()) as u16;
    let codec_private = track.codec_params.extra_data.as_ref().map_or_else(Vec::new, |d| d.to_vec());
    let time_base = track.codec_params.time_base;

    let mut packets = Vec::new();
    loop {
        match format.next_packet() {
            Ok(p) => {
                if p.track_id() != track_id {
                    continue;
                }
                let timestamp_us = time_base
                    .map(|tb| tb.calc_time(p.ts()).seconds as f64 * 1e6)
                    .unwrap_or(0.0);
                packets.push(DemuxedPacket { data: p.buf().to_vec(), timestamp_us });
            }
            Err(SymphoniaError::IoError(ref e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(e) => return Err(AudioError::Container(format!("read packet: {e}"))),
        }
    }

    Ok(Demuxed {
        codec: codec_string(codec, sample_rate),
        sample_rate,
        channels,
        codec_private,
        packets,
    })
}
