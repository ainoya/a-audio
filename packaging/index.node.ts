// Node entry point. Loads the .wasm bytes from disk (fetch of a file:// URL is not
// supported in Node), then delegates to the shared wrapper.

import { readFileSync } from "node:fs";
import { createLoad } from "./core.js";

export type { AAudio, VadTrimOptions, VadTrimResult } from "./core.js";

/** Initialize the wasm (once) and resolve to the audio API. */
export const load = createLoad(() => readFileSync(new URL("./a_audio_bg.wasm", import.meta.url)));
