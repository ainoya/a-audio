// End-to-end pipeline test (in-process, no Docker): WebM -> Silero VAD -> WebM.
//
// Fixture `speech.padded.webm` = 1s silence + ~6s speech (macOS `say`) + 1s silence.
// The pipeline must detect the speech, drop the silence, and return a valid, shorter,
// non-silent WebM.
//
//   node --test test/vad.e2e.test.ts

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { vadTrimWebm } from "../js/pipeline.ts";
import * as aaudio from "../pkg-node/a_audio.js";

const fixture = fileURLToPath(new URL("../tests/fixtures/speech.padded.webm", import.meta.url));

test("WebM -> Silero VAD -> WebM keeps speech, drops silence", async () => {
  const input = new Uint8Array(readFileSync(fixture));

  const { webm, inputDurationSec, outputDurationSec } = vadTrimWebm(input);

  // Input had ~2s of silence padding; output should be meaningfully shorter but non-empty.
  assert.ok(inputDurationSec > 7, `input duration unexpected: ${inputDurationSec}`);
  assert.ok(outputDurationSec > 1, `output too short: ${outputDurationSec}`);
  assert.ok(
    outputDurationSec < inputDurationSec - 0.5,
    `silence was not trimmed (in ${inputDurationSec}, out ${outputDurationSec})`,
  );

  // Output is a valid WebM and decodes to non-silent audio.
  assert.deepEqual([...webm.slice(0, 4)], [0x1a, 0x45, 0xdf, 0xa3], "EBML magic");
  const decoded = aaudio.decode(webm);
  assert.equal(decoded.sampleRate, 48_000);
  let peak = 0;
  for (const s of decoded.samples) peak = Math.max(peak, Math.abs(s));
  assert.ok(peak > 0.01, `output is silent (peak ${peak})`);
});

test("threshold override changes how aggressively silence is trimmed", async () => {
  const input = new Uint8Array(readFileSync(fixture));

  // A very high threshold is stricter about what counts as speech, so the kept
  // duration must not exceed the lenient default's (usually it is shorter or equal).
  const lenient = vadTrimWebm(input, { threshold: 0.3 });
  const strict = vadTrimWebm(input, { threshold: 0.9 });

  assert.ok(
    strict.outputDurationSec <= lenient.outputDurationSec + 1e-6,
    `strict (${strict.outputDurationSec}) kept more than lenient (${lenient.outputDurationSec})`,
  );
});
