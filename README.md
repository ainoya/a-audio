# a-audio

A Rust library, compiled to WebAssembly, for **encoding and decoding WebM audio**
and demuxing M4A — usable from both Node.js and the browser.

- **WebM** (Matroska container) — Opus / Vorbis audio
- **M4A** (ISO-BMFF / MP4 container) — AAC demux by default; opt-in decoding

The public API works in terms of interleaved 32-bit float PCM, so decoded audio
drops straight into a Web Audio `AudioBuffer` and encoding accepts the same layout.

> Status: **decode and encode work** for WebM/Opus, verified end-to-end. Decode also
> works for WebM/Vorbis. M4A/AAC can be demuxed for a platform decoder; an opt-in
> `aac-decoder` Cargo feature enables in-WASM AAC decoding. The pure-Rust
> **WebM/Opus muxer** is validated with
> ffprobe/ffmpeg. Opus encode/decode use libopus compiled straight into the wasm module,
> so it is a single module with one linear memory (PCM never crosses a boundary).

## Requirements

Toolchains are pinned with [mise](https://mise.jdx.dev/):

```sh
mise install          # provisions rust (latest), node 24, wasm-pack, emsdk
mise run setup        # adds the wasm32-unknown-unknown target
```

## Build

```sh
mise run build         # -> ./pkg      (target: web / bundler)
mise run build-node    # -> ./pkg-node (target: nodejs)
mise run build-npm     # -> ./dist     (publishable universal npm package)
mise run build-aac     # -> ./pkg-aac  (opt-in in-WASM AAC decoder)
```

All build steps compile libopus into the wasm module via `build.rs` (needs emsdk, and
`mise run fetch-opus` clones the libopus source — the build steps depend on it).

## Install (npm)

`mise run build-npm` assembles a single package (`dist/`) that works in **Node, the
browser, bundlers, Deno and Workers** — no native addons, no model files, no runtime deps.
The published package intentionally excludes the AAC decoder. Publish with
`cd dist && npm publish`; consume it with:

```sh
npm install a-audio
```

```js
import { load } from "a-audio";

const audio = await load();               // loads the wasm once (async)
const { samples, channels, sampleRate } = audio.decode(bytes);
const webm = audio.encodeWebmOpus(samples, channels, sampleRate);

// Whole WebM -> Silero VAD -> WebM in one call; VAD is tunable (omitted = Silero default).
const { webm: trimmed } = audio.vadTrimWebm(bytes, { threshold: 0.5, minSilenceMs: 120 });
```

The correct entry (Node vs browser) is picked automatically via the package's conditional
`exports`. In Node the wasm is read from disk; in the browser it is fetched next to the
module (bundlers emit it as an asset).

Encode/decode/mux and the whole VAD pipeline all run inside that one wasm module (libopus +
the pure-Rust muxer + tract), so no PCM crosses a module boundary.

`decode()` accepts WebM/Opus and WebM/Vorbis in the standard npm package. For M4A/AAC,
use `demux()` and pass the returned AAC packets to a platform decoder such as WebCodecs.
Consumers that explicitly accept the AAC patent-licensing considerations can build from
source with `--features aac-decoder`.

### Working in this repo

The in-repo glue (`server.ts`, `js/*.ts`, tests, bench) imports the raw wasm-bindgen module
directly (`import * as aaudio from "./pkg-node/a_audio.js"`; e.g. `aaudio.encodeOpusWebm(pcm,
channels, sampleRate, bitrate)`). It is written in **TypeScript** and runs directly on Node
24 via native type stripping — no build/emit step and no runtime dependency. `mise run
typecheck` (`tsc --noEmit`) type-checks it. Published consumers instead use the `load()` API
above.

## Error handling

Every fallible call throws a real JS `Error` with a populated `.message` (e.g.
`"unsupported format: could not sniff container"`, `"container error: ..."`), so wrap calls
in `try/catch`. Malformed, truncated or unsupported input fails in one of two ways — and
**neither crashes the process nor corrupts the module**; the same instance stays usable
afterwards (verified by fuzzing garbage / truncated / bit-flipped input):

- **Clean error** — unrecognized or unsupported input throws an `Error` whose message names
  the problem.
- **Trap** — some *truncated* WebM inputs trip an assertion inside the `symphonia` MKV
  demuxer, surfacing as a catchable `RuntimeError` (message `"unreachable"`). This is a known
  upstream limitation: `wasm32-unknown-unknown` compiles with `panic = abort`, so such a
  panic cannot be converted into a typed error — only caught. It remains catchable and
  non-fatal.

Practical guidance: always `try/catch`, treat any throw as bad input (return a 4xx from a
server), and note that a long-running process does **not** need to recreate the module after
a failed input — enforcing upload size limits and choosing a threading model are the
embedder's responsibility, not the library's.

## WebM VAD service (example app)

`server.ts` + `Dockerfile` implement a service that accepts an uploaded WebM, runs
[Silero VAD](https://github.com/snakers4/silero-vad), and returns a **speech-only** WebM
(silence removed). The **whole pipeline** — decode (libopus), VAD (via
[tract](https://github.com/sonos/tract), embedded — no onnxruntime, no external runtime),
splice, and re-encode (libopus) — runs in a single pure-Rust wasm module, so the PCM never
enters the Node heap. The service has **no npm dependencies**.

The VAD is tunable via query params (any omitted one falls back to the Silero default):
`?threshold=0.6&minSpeechMs=200&minSilenceMs=150&speechPadMs=50&bitrate=64000`.

```sh
mise run build-node
docker build -t a-audio-vad .
docker run --rm -p 8080:8080 a-audio-vad
curl --data-binary @clip.webm -H 'content-type: audio/webm' localhost:8080/process -o speech.webm
```

## Test

```sh
mise run test         # Rust unit tests on the host target
mise run test-node    # Node e2e: encode round trip + WebM->VAD->WebM pipeline + HTTP server
mise run test-wasm    # wasm-bindgen tests in a headless browser
mise run typecheck    # type-check the TypeScript glue (tsc --noEmit)
```

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.

Third-party notices are generated into `THIRD_PARTY_LICENSES.html` by `mise run licenses`
and included in the npm package. [Symphonia](https://github.com/pdeljanov/symphonia) and
`dyn-eq` are MPL-2.0; their exact source versions are linked from that file. libopus is BSD
3-Clause and the embedded Silero VAD model is MIT. See [CLAUDE.md](CLAUDE.md)
"Licensing & patents" for the AAC/M4A patent caveats.
