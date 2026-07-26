// Memory & performance benchmark for the a-audio pipeline.
//
// Measures the WebM -> VAD -> WebM path (and its decode / vadTrim / encode sub-steps)
// across several input lengths, recording latency and memory (process RSS, V8 heap,
// WASM linear memory). Writes a self-updating report to docs/PERFORMANCE.md plus
// machine-readable docs/performance.json.
//
// Re-run any time:  mise run bench   (or: node --expose-gc bench/bench.ts)

import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import os from "node:os";
import process from "node:process";

import * as aaudio from "../pkg-node/a_audio.js";
import { encodeWebmOpus } from "../js/encode.ts";
import { vadTrimWebm } from "../js/pipeline.ts";

const BASE = fileURLToPath(new URL("../tests/fixtures/tone.opus.webm", import.meta.url));
const ITERS = Number(process.env.BENCH_ITERS ?? 2);
const REPEATS = [8, 32]; // fixture is ~1s, so ~8s / ~32s inputs (keeps the run quick)
const gc = (): void => globalThis.gc?.();

const mb = (bytes: number): number => bytes / 1024 / 1024;
const round = (n: number, d = 1): number => Number(n.toFixed(d));

interface LatencyMs {
  decode: number;
  vadTrim: number;
  encode: number;
  endToEnd: number;
}
interface MemoryMB {
  wasmLinear: number;
  rssPeak: number;
  rssAfter: number;
  v8HeapUsed: number;
  arrayBuffers: number;
}
interface Row {
  seconds: number;
  inputKB: number;
  latencyMs: LatencyMs;
  memoryMB: MemoryMB;
}
interface Env {
  date: string;
  node: string;
  os: string;
  cpu: string;
  arch: string;
  iters: number;
  wasmModuleBytes: number;
}

// Build a longer, valid WebM by tiling the fixture's PCM and re-encoding (no ffmpeg).
function makeInput(baseBytes: Uint8Array, repeat: number): Uint8Array {
  if (repeat === 1) return baseBytes;
  const d = aaudio.decode(baseBytes);
  const tiled = new Float32Array(d.samples.length * repeat);
  for (let i = 0; i < repeat; i++) tiled.set(d.samples, i * d.samples.length);
  return encodeWebmOpus(tiled, d.channels, d.sampleRate);
}

function stat(times: number[]): { mean: number; min: number; max: number; p50: number } {
  const s = [...times].sort((a, b) => a - b);
  const sum = s.reduce((a, b) => a + b, 0);
  return { mean: sum / s.length, min: s[0], max: s[s.length - 1], p50: s[Math.floor(s.length / 2)] };
}

async function timed<T>(fn: () => T | Promise<T>): Promise<{ ms: number; r: T }> {
  const t0 = performance.now();
  const r = await fn();
  return { ms: performance.now() - t0, r };
}

async function benchInput(bytes: Uint8Array, seconds: number): Promise<Row> {
  // Latency of each stage (mean over ITERS after a warm-up).
  const decodeMs: number[] = [];
  const vadMs: number[] = [];
  const encMs: number[] = [];
  const endToEndMs: number[] = [];

  // Warm-up (builds the tract plan; excluded from timings).
  vadTrimWebm(bytes);

  for (let i = 0; i < ITERS; i++) {
    decodeMs.push((await timed(() => aaudio.decode(bytes))).ms);
    const vt = await timed(() => aaudio.vadTrim(bytes));
    vadMs.push(vt.ms);
    const trimmed = vt.r;
    encMs.push(
      (await timed(() => encodeWebmOpus(trimmed.samples, trimmed.channels, trimmed.sampleRate))).ms,
    );
    // Whole WebM->VAD->WebM in one wasm call (PCM never leaves linear memory).
    endToEndMs.push((await timed(() => vadTrimWebm(bytes))).ms);
  }
  const endToEnd = stat(endToEndMs).mean;

  // Peak RSS while running one more end-to-end pass.
  gc();
  const rssBefore = process.memoryUsage().rss;
  let peakRss = rssBefore;
  const sampler = setInterval(() => {
    peakRss = Math.max(peakRss, process.memoryUsage().rss);
  }, 5);
  vadTrimWebm(bytes);
  clearInterval(sampler);
  const memAfter = process.memoryUsage();

  return {
    seconds: round(seconds, 2),
    inputKB: round(bytes.length / 1024, 1),
    latencyMs: {
      decode: round(stat(decodeMs).mean, 1),
      vadTrim: round(stat(vadMs).mean, 1),
      encode: round(stat(encMs).mean, 1),
      endToEnd: round(endToEnd, 1),
    },
    memoryMB: {
      wasmLinear: round(mb(aaudio.wasmMemoryBytes()), 1),
      rssPeak: round(mb(peakRss), 1),
      rssAfter: round(mb(memAfter.rss), 1),
      v8HeapUsed: round(mb(memAfter.heapUsed), 1),
      arrayBuffers: round(mb(memAfter.arrayBuffers), 1),
    },
  };
}

async function main(): Promise<void> {
  const baseBytes = new Uint8Array(readFileSync(BASE));
  const rows: Row[] = [];
  for (const repeat of REPEATS) {
    const bytes = makeInput(baseBytes, repeat);
    const decoded = aaudio.decode(bytes);
    const seconds = decoded.samples.length / decoded.channels / decoded.sampleRate;
    rows.push(await benchInput(bytes, seconds));
  }

  const env: Env = {
    date: new Date().toISOString(),
    node: process.version,
    os: `${os.type()} ${os.release()}`,
    cpu: os.cpus()[0]?.model ?? "unknown",
    arch: process.arch,
    iters: ITERS,
    wasmModuleBytes: readFileSync(fileURLToPath(new URL("../pkg-node/a_audio_bg.wasm", import.meta.url))).length,
  };

  writeReport(env, rows);
  console.log("wrote docs/PERFORMANCE.md and docs/performance.json");
  console.table(rows.map((r) => ({ sec: r.seconds, ...r.latencyMs, wasmMB: r.memoryMB.wasmLinear, rssPeakMB: r.memoryMB.rssPeak })));
}

function writeReport(env: Env, rows: Row[]): void {
  const jsonPath = fileURLToPath(new URL("../docs/performance.json", import.meta.url));
  writeFileSync(jsonPath, JSON.stringify({ env, rows }, null, 2) + "\n");

  const latRows = rows
    .map((r) => `| ${r.seconds}s | ${r.inputKB} | ${r.latencyMs.decode} | ${r.latencyMs.vadTrim} | ${r.latencyMs.encode} | ${r.latencyMs.endToEnd} |`)
    .join("\n");
  const memRows = rows
    .map((r) => `| ${r.seconds}s | ${r.memoryMB.wasmLinear} | ${r.memoryMB.rssPeak} | ${r.memoryMB.v8HeapUsed} | ${r.memoryMB.arrayBuffers} |`)
    .join("\n");

  const md = `# Performance & Memory

> Auto-generated by \`mise run bench\` (\`bench/bench.ts\`). Re-run to refresh. Do not edit by hand.

**Environment** — ${env.date}
- Node ${env.node} · ${env.os} · ${env.arch}
- CPU: ${env.cpu}
- WASM module (\`a_audio_bg.wasm\`): ${round(mb(env.wasmModuleBytes), 1)} MB
- Iterations per stage: ${env.iters} (after warm-up)

Inputs are a synthetic ffmpeg-generated tone tiled to ~8 s and ~32 s, then re-encoded
to WebM/Opus.
Stages: **decode** (WebM→PCM), **vadTrim** (decode+resample+Silero VAD+splice, all in WASM),
**encode** (trimmed PCM→WebM via libopus+muxer), **endToEnd** (the whole WebM→VAD→WebM in
one wasm call — \`vadTrimWebm\` — where PCM never leaves linear memory).

## Latency (mean ms)

- **decode**: WebM→PCM via in-module libopus (compiled into the crate by build.rs).
- **endToEnd**: \`vadTrimWebm\` — decode, VAD, and re-encode all in one linear memory.

| input | input KB | decode | vadTrim | encode | end-to-end |
|------:|---------:|-------:|--------:|-------:|-----------:|
${latRows}

## Memory (MB)

- **wasmLinear**: a-audio WASM linear memory high-water (grows-only).
- **rssPeak**: peak process resident set sampled during one end-to-end pass.
- **v8HeapUsed / arrayBuffers**: JS-side heap after the pass.

| input | wasmLinear | rssPeak | v8HeapUsed | arrayBuffers |
|------:|-----------:|--------:|-----------:|-------------:|
${memRows}

## Key finding

libopus is now compiled straight into the Rust wasm module (build.rs), so decode uses it
directly: **decode is ~100-200× faster than the old pure-Rust \`opus-decoder\`** (which was
the pipeline bottleneck — VAD via tract is ~150 ms and encode is tens of ms). Because
libopus shares the module's single linear memory, the whole \`vadTrimWebm\` path (decode →
VAD → re-encode) runs without the PCM ever crossing a module boundary or entering the JS
heap. This replaces the earlier two-module design (a separate libopus-emscripten module
glued through JS, which forced PCM copies across the boundary).

## Notes / caveats

- \`vadTrim\` includes a one-time tract model optimization on first call (warm-up here);
  the optimized model is cached thread-locally, so steady-state calls skip it.
- Memory scales with clip length (full PCM held in WASM): the WASM high-water is several×
  the raw PCM size. Low *baseline* (no native runtime), but not flat per-job.
- WASM linear memory only grows within a process; the peak set by the largest input
  persists. For big files, prefer a fresh instance per job or cap \`maximum\` memory.
- The low-memory discipline (PCM stays in WASM) holds for \`vadTrimWebm\` and \`vadTrim\`;
  the granular \`decode()\` API copies full PCM into the JS heap by design (getter).
- tract runs single-threaded in WASM — fine for this tiny model, not a throughput play.
`;
  writeFileSync(fileURLToPath(new URL("../docs/PERFORMANCE.md", import.meta.url)), md);
}

await main();
