// Browser / bundler / Deno / Workers entry point. Passing no input makes wasm-bindgen
// default to `new URL('a_audio_bg.wasm', import.meta.url)` and fetch it — which bundlers
// (Vite, webpack) detect and emit as an asset, and browsers/Deno fetch directly.

import { createLoad } from "./core.js";

export type { AAudio, VadTrimOptions, VadTrimResult } from "./core.js";

/** Initialize the wasm (once, fetched next to this module) and resolve to the audio API. */
export const load = createLoad(() => undefined);
