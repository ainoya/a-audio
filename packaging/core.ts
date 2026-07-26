// Shared, environment-agnostic wrapper over the wasm-bindgen (web-target) module.
//
// The web target exposes an async `init(input?)` that must run before any function is
// called. `createLoad` wires that up once and hands back an ergonomic API object; the
// per-environment entry points (index.node.ts / index.browser.ts) only differ in how
// they locate the .wasm bytes. See the package README / CLAUDE.md "npm distribution".

import initWasm, * as wasm from "./a_audio.js";
import type { InitInput } from "./a_audio.js";

/**
 * Silero VAD tuning. Any field left undefined falls back to the Silero reference default
 * (threshold 0.5, minSpeechMs 250, minSilenceMs 100, speechPadMs 30). `bitrate` is the
 * output Opus bitrate in bits/sec (default 96 kbps).
 */
export interface VadTrimOptions {
  threshold?: number;
  minSpeechMs?: number;
  minSilenceMs?: number;
  speechPadMs?: number;
  bitrate?: number;
}

export interface VadTrimResult {
  webm: Uint8Array;
  inputDurationSec: number;
  outputDurationSec: number;
}

/** The ready-to-use audio API returned by `load()`. */
export interface AAudio {
  /** Decode a WebM/M4A buffer to interleaved f32 PCM (container auto-detected). */
  decode: typeof wasm.decode;
  /** Encode interleaved f32 PCM to a WebM/Opus file. */
  encodeWebmOpus(pcm: Float32Array, channels: number, sampleRate?: number, bitrate?: number): Uint8Array;
  /** Whole WebM -> Silero VAD -> WebM pipeline in one call (silence removed). */
  vadTrimWebm(bytes: Uint8Array, opts?: VadTrimOptions): VadTrimResult;
  /** Like vadTrimWebm but returns speech PCM instead of a re-encoded file. */
  vadTrim: typeof wasm.vadTrim;
  /** WebCodecs-delegation demux (codec string + description + packets). */
  demux: typeof wasm.demux;
  /** Mux pre-encoded Opus frames into WebM. */
  muxOpusWebm: typeof wasm.muxOpusWebm;
  /** Current wasm linear-memory size in bytes. */
  wasmMemoryBytes: typeof wasm.wasmMemoryBytes;
  /** Escape hatch: the raw wasm-bindgen module namespace. */
  raw: typeof wasm;
}

let instance: Promise<AAudio> | null = null;

/**
 * Build a `load()` for one environment. `getInput` returns the wasm source: raw bytes in
 * Node, or `undefined` in the browser (init then defaults to `new URL('a_audio_bg.wasm',
 * import.meta.url)` and fetches it). The wasm is initialized at most once per process.
 */
export function createLoad(getInput: () => InitInput | undefined): () => Promise<AAudio> {
  return () => {
    if (!instance) {
      const input = getInput();
      // Object form avoids wasm-bindgen's positional-arg deprecation warning; `undefined`
      // lets init default to `new URL('a_audio_bg.wasm', import.meta.url)` (browser).
      const started = input === undefined ? initWasm() : initWasm({ module_or_path: input });
      instance = Promise.resolve(started).then(buildApi);
    }
    return instance;
  };
}

function buildApi(): AAudio {
  return {
    decode: wasm.decode,
    encodeWebmOpus: (pcm, channels, sampleRate = 48_000, bitrate = 96_000) =>
      wasm.encodeOpusWebm(pcm, channels, sampleRate, bitrate),
    vadTrimWebm: (bytes, opts = {}) => {
      const { threshold, minSpeechMs, minSilenceMs, speechPadMs, bitrate = 96_000 } = opts;
      const r = wasm.vadTrimWebm(bytes, threshold, minSpeechMs, minSilenceMs, speechPadMs, bitrate);
      return { webm: r.data, inputDurationSec: r.inputDurationSec, outputDurationSec: r.outputDurationSec };
    },
    vadTrim: wasm.vadTrim,
    demux: wasm.demux,
    muxOpusWebm: wasm.muxOpusWebm,
    wasmMemoryBytes: wasm.wasmMemoryBytes,
    raw: wasm,
  };
}
