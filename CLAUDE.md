# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

A Rust library compiled to WebAssembly (via wasm-bindgen / wasm-pack) that decodes
**WebM** (Matroska; Opus/Vorbis), encodes **WebM/Opus**, demuxes **M4A**
(ISO-BMFF; AAC), and optionally decodes AAC when explicitly enabled, for use from
both Node.js and the browser. The codec strategy is **pure Rust** — avoid
pulling in C/C++ (emscripten/FFI) dependencies; that constraint is a deliberate
project decision, not an accident. The **one scoped exception is libopus**, compiled
into the wasm module for Opus encode+decode (no pure-Rust Opus encoder exists; see
"Codec strategy"). Everything else — containers, VAD, resampling — is pure Rust.

Status:
- **Decode works** for WebM (Opus/Vorbis) by default. M4A/AAC demux works, while
  in-WASM AAC decode is opt-in via the `aac-decoder` Cargo feature — `src/decode.rs`
  end-to-end against ffmpeg-generated fixtures in `tests/e2e_decode.rs`. In the wasm
  build, Opus decode uses in-module libopus (fast); on the host target it uses the
  pure-Rust `opus-decoder` crate (keeps `cargo test` free of the C toolchain).
- **WebM/Opus muxer works** — pure-Rust minimal Matroska writer in `src/container/webm.rs`
  (fills the `Muxer` trait). Round-trips through our decoder AND is validated by external
  `ffprobe`/`ffmpeg` (see `examples/remux.rs`).
- **WebM/Opus ENCODE works** — PCM → in-module libopus → our muxer → `.webm`, all in one
  wasm module (`encodeOpusWebm` in `src/lib.rs`), verified by `test/encode.e2e.test.ts`
  and externally by ffprobe/ffmpeg.
- **WebCodecs demux works** — `demux()` exposes WebM/M4A codec configuration and packets
  for a platform `AudioDecoder`. The generic WebCodecs-output `mux()` binding and M4A
  muxing are not implemented. The published universal package has working Node and browser
  entry points; the in-repo server/tests use the separate `pkg-node` development build.

## What makes it worth building (value proposition)

The core insight: **WebCodecs gives you codecs but no containers.** WebCodecs
(`AudioDecoder`/`AudioEncoder`) deliberately omits demux/mux, so nothing gets you from
a `.webm`/`.m4a` file to PCM (or back) on its own. This library is that missing layer.

- **Pairs with WebCodecs** — pure-Rust/WASM demux feeds coded packets to the platform's
  codec; WebM/Opus output can be muxed in-WASM. Generic WebCodecs-output muxing is planned.
- **One build for Node + browser + edge** — no native addons (node-gyp), no per-OS
  binaries; works in Cloudflare Workers / Deno / serverless.
- **Small, dual-licensed core** vs `ffmpeg.wasm` (20-30 MB, LGPL/GPL, heavy). Two audio
  containers, size-optimized WASM; bundled third-party notices include the MPL-2.0
  components.
- **Royalty-free path is fully self-contained** — WebM/Opus encode+decode and
  WebM/Vorbis decode run entirely in WASM, so they work even where WebCodecs is absent
  (e.g. Node). Vorbis encode is not implemented.
- **Known weak corner:** Node + AAC. Node has no native WebCodecs, and an in-WASM AAC
  codec hits patents — so AAC is browser-first; in Node, steer users to Opus.

## Codec strategy (decided)

**Delegate patented codecs to WebCodecs by default; keep royalty-free codecs in-WASM.**
Two paths are selected by codec and build features:

- **In-WASM path** — Opus/Vorbis (royalty-free) by default. Decode is fully in-crate;
  encode muxes in-crate but the Opus *codec* is bundled libopus-WASM (see
  "Encode: WebM/Opus"). AAC decode is available only in explicit `aac-decoder` builds.
  JS API: `decode(bytes) -> DecodedAudio`,
  `encodeOpusWebm(samples, ...) -> Uint8Array`.
- **WebCodecs-delegation path** — in the standard build, AAC handling stops at the
  container boundary and does not link an AAC codec. JS API:
  `demux(bytes) -> DemuxResult` (codec string + `description` + `EncodedPacket`s, ready
  for `AudioDecoder.configure()`). Generic `mux(...)` for re-wrapping platform-encoded
  packets is planned, not implemented. See [Licensing & patents](#licensing--patents).

The implemented output format is **WebM/Opus**, the project's lower-risk, royalty-free
path. M4A/MP4 output is not implemented. If it is added, prefer Opus-in-MP4 where
compatibility allows and delegate AAC encoding to a platform codec.

### Encode & decode: WebM/Opus (done — libopus compiled INTO the wasm module)

WebM audio is Opus or Vorbis only, and **no mature pure-Rust Opus/Vorbis *encoder* exists**
(verified on crates.io: `opus-oxide` is v0.0.1 pre-alpha; the rest are C bindings). Node
also has no native WebCodecs, so the browser's delegation trick does not apply there.

Decision (user): **bundle libopus** for the Opus codec — the one exception to the pure-Rust
rule. libopus is compiled **straight into the Rust `wasm32-unknown-unknown` module** by
`build.rs`, so there is a **single wasm module with one linear memory**. This is the key
property: PCM never crosses a module boundary or enters the JS heap for the codec step.
(Earlier this was two modules — a separate libopus-emscripten module glued through JS —
which forced PCM copies across the boundary; that design is gone.)

```
input .webm ─► [ ONE wasm module: demux(Rust) → libopus decode → …VAD… →
                 libopus encode → WebmMuxer(Rust) ] ─► output .webm
                 (all in one linear memory)
```

How the in-module build works (see the verified spike notes — only ~7 external symbols):
- `build.rs` — **wasm32 only**: compiles the 137 libopus C sources (listed in
  `native/opus_sources.txt`, captured from upstream cmake) + `native/opus_shim.c` with the
  emsdk `clang` targeting `wasm32-unknown-unknown`, via the `cc` crate, and static-links
  the result. Host builds skip this entirely.
- `src/opus_ffi.rs` — FFI to the `aa_opus_*` wrapper + the C-runtime shims libopus needs on
  the bare target: `malloc`/`free` routed to Rust's allocator (16-byte size-prefixed), and
  `cos/exp/exp2/log/log10` as `#[no_mangle]` wrappers over the `libm` crate. (memcpy/memset
  come from compiler-builtins; `__stack_pointer`/`__indirect_function_table` from wasm-ld.)
- `native/opus_shim.c` — thin libopus wrapper (`aa_opus_create/encode/destroy` +
  `aa_opus_dec_*`), NO `<emscripten.h>` so it links with wasm-bindgen.
- `src/decode.rs` — Opus decode is cfg-split: **wasm32 → in-module libopus** (`opus_ffi`),
  **host → pure-Rust `opus-decoder`** (so `cargo test` needs no C toolchain).
- `src/lib.rs` — `encodeOpusWebm(pcm, channels, sampleRate, bitrate?)` does libopus encode
  (20 ms frames, zero-pads the tail) + `WebmMuxer`, all in-module. `muxOpusWebm(...)` (the
  old flattened-frames muxer entry) remains for the container-only path.

Build the source once (`mise run fetch-opus` clones libopus `v1.5.2` into `native/opus` and
writes the minimal `config.h`; `native/opus` is git-ignored, the manifest is tracked).
`build`/`build-node` depend on it. Requires emsdk (provisioned by `mise install`).

Refinement TODO: OpusHead pre-skip is written as 0 (decoders tolerate it; exact A/V sync
would set the encoder's real look-ahead).

## WebM VAD service (Docker)

A sample application that ties the whole thing together: upload a WebM, run Silero VAD,
get back a **speech-only** WebM (silence removed).

```
.webm ──[a-audio WASM: vadTrimWebm]──────────────────────────────────────► .webm
        decode(libopus) → downmix+resample(16k) → Silero VAD(tract) → splice
        → libopus encode → WebmMuxer   (ALL in one linear memory; PCM never
        crosses a module boundary or enters the JS heap — bytes in, bytes out)
```

**The whole pipeline runs in ONE wasm module.** VAD is pure-Rust tract (no onnxruntime-node,
no external runtime), and with libopus now compiled into the same module (see "Encode &
decode"), decode/encode share that linear memory too — so the full-length PCM never enters
the Node heap. This kills the native addon's resident memory. The cost is a larger wasm
binary (tract + the embedded 2.2 MB model + libopus) — a one-time download, not resident
memory.

- `src/vad.rs` — Silero via **tract** (pure-Rust ONNX). Model embedded with `include_bytes!`.
  512-sample windows @16k, LSTM state threaded, `get_speech_timestamps`-style hysteresis.
  The optimized `TypedModel` is cached thread-locally (the `into_optimized` pass is the
  expensive part; `into_runnable` is rebuilt per call).
- `src/audio.rs` — downmix / linear resample / segment splicing (moved out of JS).
- `src/lib.rs` `vadTrimWebm(bytes, threshold?, minSpeechMs?, minSilenceMs?, speechPadMs?,
  bitrate?) -> VadWebm` — the whole WebM→VAD→WebM pipeline in one call (decode+VAD+encode,
  PCM stays in wasm). VAD segmentation is tunable (any omitted param → Silero default via
  `vad_opts`); `vadTrim(bytes, threshold?, …) -> VadTrimmed` takes the same tuning and
  returns speech PCM instead of a re-encoded file. `src/vad.rs`'s `VadOptions` is the core.
- `js/pipeline.ts` — thin: `vadTrimWebm(bytes, opts?)` takes a `VadTrimOptions` object
  (`threshold`/`minSpeechMs`/`minSilenceMs`/`speechPadMs`/`bitrate`), calls the Rust
  `vadTrimWebm`, and renames `.data` → `.webm`.
- `server.ts` — HTTP `POST /process` (raw WebM in, WebM out); VAD params accepted as query
  string (`?threshold=0.6&minSilenceMs=150…`). **No npm dependencies.** `Dockerfile`
  (node:24-slim runs the `.ts` via native type stripping, no `npm install`, no model file).

**Model prep (`native/fold_silero.py`, needs the `.venv-onnx` tooling):** tract cannot
analyse the stock Silero model's `If` (8k/16k sample-rate branch). The script pins
sr=16000, inlines the 16k branch, and onnxsim-folds the now-constant nested `If`s into a
plain conv/LSTM graph → `models/silero_vad_16k.onnx` (tracked; it's a build input for
`include_bytes!`). Source model: **`onnx-community/silero-vad`** (HF) via `mise run fetch-model`
— NOT silero-vad `master`, whose onnx returns ~0 for all windows under both onnxruntime and
tract. Regenerate: `mise run prepare-model`.

Tests (`node --test 'test/*.test.ts'`, or `mise run test-node`):
- `test/vad.e2e.test.ts` — in-process pipeline on an ffmpeg-generated synthetic tone;
  verifies that non-speech is removed and the cached VAD remains reusable.
- `test/server.e2e.test.ts` — spawns `server.ts`, uploads over HTTP.
- `test/docker.e2e.test.ts` — builds/runs the image and uploads; **auto-skips if the
  Docker daemon is down**. All committed audio fixtures are generated synthetic tones;
  do not commit macOS System Voice output because its license prohibits public sharing.

## Toolchain & commands

Toolchains are managed by **mise** (`mise.toml`), pinned to latest Rust and Node,
plus `cargo:wasm-pack` and `cargo:cargo-about`. Run tasks through mise so versions
stay consistent:

- `mise install` — provision rust, node, wasm-pack, cargo-about, emsdk
- `mise run setup` — `rustup target add wasm32-unknown-unknown` (needed once after install)
- `mise run fetch-opus` — clone libopus source for the in-module wasm build (`build`/`build-node` depend on it)
- `mise run build` / `mise run build-node` — wasm-pack build for web / Node.js into `pkg/` / `pkg-node/`
  (both trigger `build.rs`, which compiles libopus into the wasm module — needs emsdk)
- `mise run build-aac` / `mise run build-node-aac` — opt-in builds with the in-WASM AAC decoder
- `mise run build-npm` — assemble the publishable **universal** npm package into `dist/`
  (depends on the standard `build` and generated third-party `licenses`; see "npm distribution")
- `mise run licenses` — regenerate `THIRD_PARTY_LICENSES.html` for the standard wasm build
- `mise run check` — `cargo check --all-targets` (fast type-check, no wasm, no libopus)
- `mise run test` — host-target Rust unit tests (`cargo test`; Opus via pure-Rust `opus-decoder`)
- `mise run test-wasm` — `wasm-pack test --headless --firefox`
- `mise run test-node` — Node e2e (depends on `build-node` only; libopus + model are baked in)
- `mise run typecheck` — `tsc --noEmit` over the TypeScript glue (needs `npm install` for
  `@types/node` + `typescript`, both devDependencies)
- `mise run bench` — memory & latency benchmark; regenerates `docs/PERFORMANCE.md`

**JS/TS glue.** `server.ts`, `js/*.ts`, `test/*.test.ts`, and `bench/bench.ts` are
TypeScript run **directly by Node 24** via native type stripping — no build/emit
step, no runtime deps. Two consequences: relative imports keep the `.ts` extension
(e.g. `import { vadTrimWebm } from "./js/pipeline.ts"`), and `tsconfig.json` sets
`allowImportingTsExtensions` + `noEmit` (type-check only). Types for the wasm module come
from the wasm-pack-generated `pkg-node/a_audio.d.ts`.

**Performance (see `docs/PERFORMANCE.md`, regenerate with `mise run bench`):** the pure-Rust
`opus-decoder` runs at only ~2-3× realtime and was the pipeline bottleneck (VAD ~150 ms,
encode tens of ms). Fixed by compiling **libopus into the wasm module** (build.rs): `decode()`
is now ~100-200× faster (3089 ms → ~11 ms for 8 s) AND stays in one linear memory, so the
whole `vadTrimWebm` path (decode→VAD→encode) runs without PCM ever crossing a boundary.
`opt-level=3` does NOT change decode latency (algorithmic cost) — but note the release profile
is now `opt-level="s"` for the *Rust* code; libopus is compiled at `-O2` by build.rs regardless.

Run a single Rust test: `cargo test sniff_detects_webm_magic` (or `mise exec -- cargo test <name>`).

The `rlib` crate-type (see `Cargo.toml`) exists so logic is testable on the host
target with plain `cargo test` — no wasm needed. Keep pure logic host-testable; only
the wasm-bindgen boundary requires `test-wasm`.

## npm distribution (universal package)

`mise run build-npm` assembles a **single npm package** (into `dist/`) that runs in Node,
the browser, bundlers (Vite/webpack), Deno and Workers. Publish with `cd dist && npm publish`.

How it is built (`packaging/build-npm.sh`, `packaging/*.ts`, `packaging/package.dist.json`):
- The **web-target** wasm-bindgen output (`pkg/`, from `mise run build`) is the codec core.
  Its `init(input?)` must run before any call: with no arg it defaults to
  `new URL('a_audio_bg.wasm', import.meta.url)` (browser/bundler fetch); given bytes it
  instantiates (Node, which can't fetch a `file:` URL).
- A hand-written wrapper (`packaging/core.ts` + per-env `index.node.ts` / `index.browser.ts`)
  exposes an async `load()` → ergonomic API (`decode`, `encodeWebmOpus`,
  `vadTrimWebm(bytes, opts)`, …). `core.ts` calls `init` once; the two entries only differ
  in how they locate the wasm (Node `readFileSync`, browser default URL). tsc compiles them
  to `.js` + `.d.ts` in `dist/`.
- `dist/package.json` uses **conditional `exports`** (`node` → `index.node.js`, `browser`/
  `deno`/`default` → `index.browser.js`). Node always matches its built-in `node` condition;
  browser bundlers set `browser`/`import` (no `node`) and get the browser entry. The raw
  wasm-bindgen module is also exposed at `a-audio/raw`.

Note the two wasm builds serve different consumers: `pkg-node/` (nodejs target, sync) is
what the **in-repo dev harness** imports directly (`server.ts`, tests, bench); `pkg/` (web
target) feeds the **published** universal package via the `load()` wrapper. Verify a build
with `cd dist && npm pack --dry-run` (or `npm install <abs dist path>` in a scratch project,
then `import { load } from "a-audio"`).

## Architecture

The intended architecture keeps containers and codecs decoupled, but the current
implementation has two paths. The WebCodecs-delegation path exposes opaque packets through
`src/demux.rs`. The self-contained decode path in `src/decode.rs` pragmatically combines a
Symphonia format reader with Symphonia/libopus decoding. The traits under `src/container/`
and `src/codec/` describe the target separation; several implementations are still
scaffolding and are not the path used by `decode()`.

- `src/format.rs` — `Container` (WebM, M4a) and `Codec` (Opus, Vorbis, Aac) enums;
  `Container::sniff()` detects format from magic bytes (EBML `1A 45 DF A3`; ISO `ftyp`).
- `src/demux.rs` — implemented standalone WebM/M4A demux for the WebCodecs path.
- `src/decode.rs` — implemented self-contained WebM and optional M4A decode path.
- `src/container/` — `Demuxer`/`Muxer` traits over `Packet` + `TrackInfo`; the WebM/Opus
  muxer is implemented, while standalone WebM/M4A demux and M4A mux trait implementations
  remain scaffolding.
- `src/codec/` — target `Decoder`/`Encoder` trait structure. The Opus, Vorbis, and AAC
  trait implementations remain scaffolding; production decode currently lives in
  `src/decode.rs`.
- `src/pcm.rs` — `AudioBuffer`: the neutral interchange type. Samples are **interleaved
  f32** (L,R,L,R,...). Web Audio `AudioBuffer` exposes separate arrays per channel, so JS
  callers must deinterleave when copying into it.
- `src/error.rs` — `AudioError` + `Result`; converts to a thrown JS `Error` at the boundary
  via `JsError` (a real `Error` with a populated `.message` and `instanceof Error`, NOT a bare
  string). Failure contract (fuzz-verified — bad input never crashes the process or poisons the
  singleton instance): most malformed/unsupported input throws a clean typed error; some
  *truncated* WebM trips a `panic!` inside the `symphonia` MKV demuxer that surfaces as a
  catchable `RuntimeError("unreachable")` — unavoidable to convert to a typed error because
  `wasm32-unknown-unknown` uses `panic = abort` (no `catch_unwind`). Both are catchable and the
  instance stays reusable. Upload-size caps and threading are the embedder's concern, not ours.
- `src/opus_ffi.rs` — **wasm32 only**: FFI to in-module libopus + its C-runtime shims
  (malloc/free, cos/exp/exp2/log/log10). Compiled by `build.rs`. See "Encode & decode".
- `src/lib.rs` — wasm-bindgen entry. Public JS API: `decode(bytes) -> DecodedAudio`
  (auto-detects container), `encodeOpusWebm(pcm, channels, sampleRate, bitrate?) -> Uint8Array`
  (in-module libopus + muxer), `vadTrimWebm(...)`, `vadTrim(...)`, `demux(...)`, `muxOpusWebm(...)`.
  `decode_inner` is the host-testable Rust entry point (no `JsValue`).

Data flow:
- Self-contained decode: `bytes -> Symphonia format reader -> Symphonia/libopus -> AudioBuffer`
- Platform decode: `bytes -> demux() -> encoded packets -> WebCodecs AudioDecoder`
- WebM/Opus encode: `AudioBuffer -> libopus -> packets -> WebmMuxer -> bytes`

When extending the architecture, keep container parsing and codec work separate where
practical. Either complete and wire the relevant traits or update the integrated
`decode.rs` path explicitly; do not describe scaffolding as implemented functionality.

## Codec landscape (important constraint)

The pure-Rust decision collides with a real gap: mature pure-Rust support is uneven.
Before adding a dependency, verify it is actually pure Rust (no `*-sys` C bindings).

- **Decode** is well-covered by [Symphonia] (already a dependency): ISO-MP4/M4A and
  MKV/WebM demuxers, Vorbis by default, and AAC-LC behind `aac-decoder`.
  **Symphonia does NOT decode Opus** — so
  `src/decode.rs` uses Symphonia's MKV reader to demux Opus packets, then decodes them with
  **in-module libopus on wasm32** and the pure-Rust `opus-decoder` crate on the host target
  (cfg-split, so `cargo test` needs no C toolchain). Tested (`tests/e2e_decode.rs`). Trap:
  `moosicbox_opus` looks Symphonia-native but unconditionally pulls `audiopus`/`audiopus_sys`
  (C libopus) → rejected. Vet every codec crate's tree.
- **Encode** — no mature *pure-Rust* Opus encoder exists, so Opus encode uses **libopus
  compiled into the wasm module** (build.rs; the one scoped C exception — see "Encode &
  decode"). AAC encode is delegated to a platform codec; AAC decode is also delegated by
  default but can be explicitly compiled in with `aac-decoder`.
- **WebM muxing** is implemented in pure Rust — a minimal Matroska writer in
  `container/webm.rs` (single Opus track, SimpleBlocks, cluster-split on the i16 timecode
  limit; no cues/seeking). Externally validated with ffprobe/ffmpeg. The `mp4` dependency
  can write ISO-BMFF, but M4A muxing is not yet wired into this library.

The default in-WASM codec work is Opus (libopus) + Vorbis (Symphonia decode). AAC goes
in-WASM only when the `aac-decoder` Cargo feature is explicitly enabled; the published npm
package never enables it. Beyond the scoped libopus exception, do not reach for another
C/emscripten dependency without raising it with the user — that would reverse a project
decision.

[Symphonia]: https://github.com/pdeljanov/symphonia

## Licensing & patents

Two independent axes — pure Rust addresses only the first:

- **Software license (copyright).** Our own code is `MIT OR Apache-2.0`. Vet each
  dependency: Symphonia is **MPL-2.0** (file-level copyleft — fine to link into this
  library) and tract brings in the MPL-2.0 `dyn-eq` crate; `mp4` and wasm-bindgen are
  permissive. `mise run licenses` generates the notices and source links required by the
  published npm package. Confirm the license of any new dependency before adding it.
- **Patents (follow the algorithm, not the language).** Reimplementing a codec in pure
  Rust does NOT avoid its patents.
  - **Opus, Vorbis, WebM/Matroska** — royalty-free by design and the project's
    lower-risk implementation path.
  - **AAC (M4A default)** — patent-encumbered (Via LA pool); encode and decode can both
    be royalty-bearing. Pure Rust does not change this. Core AAC-LC patents (1997-era)
    are likely largely expired, but HE-AAC (SBR/PS) and jurisdiction differences remain.
    Not legal advice — get review before commercial distribution.

Practical consequence: the **WebM + Opus/Vorbis** path is the low-risk core. The standard
npm build demuxes M4A but delegates AAC decode to the platform. Treat opt-in
`aac-decoder` builds as needing an explicit patent scope decision, and raise patent
questions with the user rather than deciding silently.

## Conventions

- WASM binaries ship to clients: the release profile optimizes for size (`opt-level="s"`,
  `lto=true`). Keep an eye on `pkg/` output size when adding dependencies.
- All fallible public functions return `Result<_, JsValue>` via `AudioError`; keep the
  internal `Result<T> = Result<T, AudioError>` alias for Rust-internal code.
- This is (or will be) a public repository: write code comments and docs in **English**.
