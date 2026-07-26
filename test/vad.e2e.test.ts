// End-to-end pipeline test (in-process, no Docker): WebM -> Silero VAD -> WebM.
//
// The fixture is a synthetic 440 Hz tone generated with ffmpeg. It is intentionally
// non-speech, so the pipeline must remove it and return a valid empty WebM container.
//
//   node --test test/vad.e2e.test.ts

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { vadTrimWebm } from "../js/pipeline.ts";

const fixture = fileURLToPath(new URL("../tests/fixtures/tone.opus.webm", import.meta.url));

test("WebM -> Silero VAD -> WebM removes synthetic non-speech audio", async () => {
  const input = new Uint8Array(readFileSync(fixture));

  const { webm, inputDurationSec, outputDurationSec } = vadTrimWebm(input);

  assert.ok(inputDurationSec > 0.9, `input duration unexpected: ${inputDurationSec}`);
  assert.equal(outputDurationSec, 0);
  assert.ok(webm.length > 4);
  assert.deepEqual([...webm.slice(0, 4)], [0x1a, 0x45, 0xdf, 0xa3], "EBML magic");
});

test("VAD remains reusable after producing an empty result", async () => {
  const input = new Uint8Array(readFileSync(fixture));

  const first = vadTrimWebm(input);
  const second = vadTrimWebm(input);
  assert.equal(first.outputDurationSec, 0);
  assert.equal(second.outputDurationSec, 0);
});
