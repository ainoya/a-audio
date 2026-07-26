// HTTP-level e2e: start server.ts as a subprocess, upload a WebM like a browser would
// (`fetch(url, { method: "POST", body })`), and check the returned WebM.
//
// This exercises the exact code path the Docker container runs, without needing Docker.
//
//   node --test test/server.e2e.test.ts

import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const fixture = fileURLToPath(new URL("../tests/fixtures/tone.opus.webm", import.meta.url));
const PORT = 8137;
const BASE = `http://127.0.0.1:${PORT}`;

let child: ChildProcess | undefined;

async function waitForHealth(timeoutMs = 20_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const r = await fetch(`${BASE}/health`);
      if (r.ok) return;
    } catch {
      // not up yet
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error("server did not become healthy in time");
}

before(async () => {
  child = spawn("node", ["server.ts"], {
    cwd: root,
    env: { ...process.env, PORT: String(PORT) },
    stdio: "ignore",
  });
  await waitForHealth();
});

after(() => {
  child?.kill();
});

test("POST /process removes synthetic non-speech audio", async () => {
  const input = readFileSync(fixture);

  const res = await fetch(`${BASE}/process`, {
    method: "POST",
    headers: { "content-type": "audio/webm" },
    body: input,
  });

  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "audio/webm");

  const inDur = Number(res.headers.get("x-input-duration"));
  const outDur = Number(res.headers.get("x-output-duration"));
  assert.ok(inDur > 0.9, `input duration unexpected: ${inDur}`);
  assert.equal(outDur, 0);

  const webm = new Uint8Array(await res.arrayBuffer());
  assert.deepEqual([...webm.slice(0, 4)], [0x1a, 0x45, 0xdf, 0xa3], "EBML magic");
  assert.ok(webm.length > 4);
});
