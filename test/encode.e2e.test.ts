// Node end-to-end test: PCM -> WebM/Opus encode -> decode round trip.
//
// Proves the full encode path works in Node: in-module libopus encodes, our pure-Rust
// muxer wraps it into WebM, and our decoder recovers non-silent audio.
//
//   node --test 'test/*.test.ts'

import { test } from "node:test";
import assert from "node:assert/strict";

import { encodeWebmOpus } from "../js/encode.ts";
import * as aaudio from "../pkg-node/a_audio.js";

const SAMPLE_RATE = 48_000;
const CHANNELS = 2;

function sineStereo(seconds: number, freq = 440): Float32Array {
  const frames = SAMPLE_RATE * seconds;
  const pcm = new Float32Array(frames * CHANNELS);
  for (let i = 0; i < frames; i++) {
    const s = Math.sin((2 * Math.PI * freq * i) / SAMPLE_RATE) * 0.5;
    pcm[i * CHANNELS] = s;
    pcm[i * CHANNELS + 1] = s;
  }
  return pcm;
}

test("PCM -> WebM/Opus -> decode round trips without breaking", async () => {
  const pcm = sineStereo(1);

  const webm = encodeWebmOpus(pcm, CHANNELS, SAMPLE_RATE, 96_000);

  // Structurally a WebM (EBML magic) and non-trivial in size.
  assert.ok(webm.length > 1000, `webm too small: ${webm.length}`);
  assert.deepEqual([...webm.slice(0, 4)], [0x1a, 0x45, 0xdf, 0xa3], "EBML magic");

  // Decode it back with our own decoder.
  const audio = aaudio.decode(webm);
  assert.equal(audio.sampleRate, SAMPLE_RATE);
  assert.equal(audio.channels, CHANNELS);

  const samples = audio.samples;
  const frames = samples.length / CHANNELS;
  assert.ok(frames > 24_000, `too few frames: ${frames}`);

  let peak = 0;
  for (const s of samples) peak = Math.max(peak, Math.abs(s));
  assert.ok(peak > 0.01, `decoded audio is silent (peak ${peak})`);
});
