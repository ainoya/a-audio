// WebM/Opus encoder glue.
//
// Thin wrapper over the Rust WASM module's in-module encoder: libopus (compiled into
// the same module by build.rs) does PCM -> Opus, and the pure-Rust muxer wraps it in
// WebM — all in ONE linear memory, so the PCM never crosses a module boundary. This
// replaces the earlier two-module design (a separate libopus-emscripten module glued
// in JS). See CLAUDE.md "Encode: WebM/Opus".

import * as aaudio from "../pkg-node/a_audio.js";

/**
 * Encode interleaved Float32 PCM into a WebM/Opus byte buffer.
 *
 * @param pcm interleaved samples (L,R,L,R,... for stereo)
 * @param channels channel count
 * @param sampleRate Opus operates at 48 kHz
 * @param bitrate target bitrate in bits/sec
 * @returns a .webm file
 */
export function encodeWebmOpus(
  pcm: Float32Array,
  channels: number,
  sampleRate = 48_000,
  bitrate = 96_000,
): Uint8Array {
  return aaudio.encodeOpusWebm(pcm, channels, sampleRate, bitrate);
}
