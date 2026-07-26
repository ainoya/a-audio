// WebM -> Silero VAD -> WebM pipeline.
//
//   .webm --[a-audio WASM: vadTrimWebm]--> .webm
//
// The ENTIRE pipeline — decode (libopus), resample, Silero VAD (tract, embedded),
// speech-splicing, and re-encode (libopus) — runs inside the single pure-Rust WASM
// module. No onnxruntime-node, and the PCM never enters the Node heap OR crosses a
// module boundary: input WebM bytes go in, speech-only WebM bytes come out.
// See CLAUDE.md "WebM VAD service".

import * as aaudio from "../pkg-node/a_audio.js";

/**
 * Silero VAD tuning. Any field left undefined falls back to the Silero reference default
 * (threshold 0.5, minSpeechMs 250, minSilenceMs 100, speechPadMs 30). `bitrate` is the
 * output Opus bitrate in bits/sec (default 96 kbps).
 */
export interface VadTrimOptions {
  /** Speech probability threshold in [0,1]; higher = stricter. */
  threshold?: number;
  /** Discard detected speech shorter than this many ms. */
  minSpeechMs?: number;
  /** Do not split on silences shorter than this many ms. */
  minSilenceMs?: number;
  /** Padding added before/after each speech segment, in ms. */
  speechPadMs?: number;
  /** Output Opus bitrate, bits/sec. */
  bitrate?: number;
}

export interface VadTrimResult {
  webm: Uint8Array;
  inputDurationSec: number;
  outputDurationSec: number;
}

/**
 * Keep only the speech in a WebM/Opus buffer, returning a new WebM/Opus buffer.
 * All work happens inside the WASM module (see the file header).
 */
export function vadTrimWebm(webmBytes: Uint8Array, opts: VadTrimOptions = {}): VadTrimResult {
  const { threshold, minSpeechMs, minSilenceMs, speechPadMs, bitrate = 96_000 } = opts;

  const result = aaudio.vadTrimWebm(
    webmBytes,
    threshold,
    minSpeechMs,
    minSilenceMs,
    speechPadMs,
    bitrate,
  );

  return {
    webm: result.data,
    inputDurationSec: result.inputDurationSec,
    outputDurationSec: result.outputDurationSec,
  };
}
