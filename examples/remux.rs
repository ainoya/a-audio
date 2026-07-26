//! Demux an Opus WebM and re-mux it through a-audio's pure-Rust WebM muxer.
//! Used to validate the muxer output against external tools (ffprobe).
//!
//!   cargo run --example remux -- <in.webm> <out.webm>

use std::io::Cursor;

use a_audio::container::{Muxer, Packet, TrackInfo, webm::WebmMuxer};
use a_audio::format::Codec;

use symphonia::core::codecs::CODEC_TYPE_OPUS;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

fn main() {
    let mut args = std::env::args().skip(1);
    let input_path = args.next().expect("usage: remux <in.webm> <out.webm>");
    let output_path = args.next().expect("usage: remux <in.webm> <out.webm>");

    let input = std::fs::read(&input_path).expect("read input");
    let mss = MediaSourceStream::new(Box::new(Cursor::new(input)), Default::default());
    let mut format = symphonia::default::get_probe()
        .format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default())
        .expect("probe")
        .format;

    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec == CODEC_TYPE_OPUS)
        .expect("opus track");
    let track_id = track.id;
    let channels = track.codec_params.channels.map_or(2, |c| c.count()) as u16;
    let head = track.codec_params.extra_data.as_ref().map_or_else(Vec::new, |d| d.to_vec());

    let mut packets = Vec::new();
    while let Ok(p) = format.next_packet() {
        if p.track_id() == track_id {
            packets.push(Packet { data: p.buf().to_vec(), timestamp: None });
        }
    }

    let info = TrackInfo { codec: Codec::Opus, sample_rate: 48_000, channels, codec_private: head };
    let webm = WebmMuxer::default().mux(&info, &packets).expect("mux");
    std::fs::write(&output_path, &webm).expect("write output");
    eprintln!("wrote {} bytes, {} packets", webm.len(), packets.len());
}
