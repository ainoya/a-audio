//! MP4 / M4A (ISO Base Media File Format) container.
//!
//! Demux via Symphonia's `isomp4` reader; mux via the `mp4` crate, which supports
//! writing ISO-BMFF. Both are pure Rust.

use super::{Demuxer, Muxer, Packet, TrackInfo};
use crate::error::{AudioError, Result};

#[derive(Default)]
pub struct Mp4Demuxer;

impl Demuxer for Mp4Demuxer {
    fn demux(&mut self, _input: &[u8]) -> Result<(TrackInfo, Vec<Packet>)> {
        Err(AudioError::NotImplemented("M4A demux (wire up Symphonia isomp4 reader)"))
    }
}

#[derive(Default)]
pub struct Mp4Muxer;

impl Muxer for Mp4Muxer {
    fn mux(&mut self, _track: &TrackInfo, _packets: &[Packet]) -> Result<Vec<u8>> {
        Err(AudioError::NotImplemented("M4A mux (wire up `mp4` writer)"))
    }
}
