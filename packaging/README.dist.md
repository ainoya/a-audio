# a-audio

WebM/M4A audio **encode & decode** (Opus/Vorbis/AAC) in a single WebAssembly module,
with **Silero VAD** built in. One package for **Node, the browser, bundlers, Deno and
Workers** — no native addons, no model files, no runtime dependencies.

libopus and the Silero VAD model are compiled straight into the wasm module, so the whole
decode → VAD → encode pipeline runs in one linear memory (the PCM never crosses a module
boundary or enters the JS heap).

## Install

```sh
npm install a-audio
```

## Usage

The wasm is loaded once via an async `load()`; the resolved object is the API. The same
code works in Node and the browser (the correct entry is picked automatically through the
package's conditional exports).

```js
import { load } from "a-audio";

const audio = await load();

// Decode a WebM/M4A file to interleaved f32 PCM (container auto-detected).
const { samples, channels, sampleRate } = audio.decode(bytes);

// Encode interleaved f32 PCM to WebM/Opus.
const webm = audio.encodeWebmOpus(samples, channels, sampleRate, /* bitrate */ 96_000);

// Whole WebM -> Silero VAD -> WebM (silence removed) in one call. VAD is tunable;
// omitted options fall back to the Silero defaults.
const { webm: trimmed, inputDurationSec, outputDurationSec } = audio.vadTrimWebm(bytes, {
  threshold: 0.5,     // speech probability threshold in [0,1]
  minSpeechMs: 250,   // discard speech shorter than this
  minSilenceMs: 100,  // don't split on silences shorter than this
  speechPadMs: 30,    // padding around each kept segment
  bitrate: 96_000,    // output Opus bitrate
});
```

### API

- `decode(bytes) => { sampleRate, channels, samples }` — auto-detects WebM/M4A.
- `encodeWebmOpus(pcm, channels, sampleRate?, bitrate?) => Uint8Array`
- `vadTrimWebm(bytes, opts?) => { webm, inputDurationSec, outputDurationSec }`
- `vadTrim(bytes, threshold?, minSpeechMs?, minSilenceMs?, speechPadMs?) => VadTrimmed` — speech PCM instead of a re-encoded file.
- `demux(bytes)` / `muxOpusWebm(...)` — WebCodecs-delegation path (AAC etc.).
- `raw` — the underlying wasm-bindgen module (also importable as `a-audio/raw`).

### Error handling

Every call throws a real JS `Error` with a populated `.message`, so wrap calls in
`try/catch`. Malformed/truncated/unsupported input fails without crashing the process or
corrupting the module — the same loaded instance stays usable (verified by fuzzing). Most
bad input throws a descriptive `Error` (`"unsupported format: ..."`); some *truncated* WebM
trips an assertion in the `symphonia` demuxer and surfaces as a catchable `RuntimeError`
(`"unreachable"`) — still catchable and non-fatal. Treat any throw as bad input.

Enforcing upload size limits and choosing a threading model (the call is synchronous — offload
to a worker if you must keep an event loop responsive) are the embedder's responsibility.

### Notes

- **Node** loads the wasm from disk; **browsers/bundlers** fetch it next to the module
  (`new URL('a_audio_bg.wasm', import.meta.url)`), which Vite/webpack emit as an asset.
- AAC is decode-only and browser-first (via WebCodecs); in Node prefer Opus. See the
  project repository for the codec/patent details.

## License

MIT OR Apache-2.0
