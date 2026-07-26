// Docker container e2e: build the image, run it, upload a WebM over HTTP, check the
// speech-only WebM response. Auto-skips when the Docker daemon is unavailable.
//
// Requires the prebuilt artifact (mise run build-node — libopus + VAD model are baked in).
//
//   node --test test/docker.e2e.test.ts

import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, execSync, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const fixture = fileURLToPath(new URL("../tests/fixtures/speech.padded.webm", import.meta.url));
const IMAGE = "a-audio-vad:test";
const PORT = 8138;

const dockerUp: boolean = (() => {
  try {
    execSync("docker info", { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
})();

async function waitForHealth(base: string, timeoutMs = 30_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      if ((await fetch(`${base}/health`)).ok) return;
    } catch {
      /* not up yet */
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error("container did not become healthy");
}

test(
  "docker: upload WebM -> speech-only WebM",
  { skip: dockerUp ? false : "Docker daemon not available" },
  async () => {
    execFileSync("docker", ["build", "-t", IMAGE, "."], { cwd: root, stdio: "inherit" });

    const cid = execFileSync("docker", [
      "run", "-d", "--rm", "-p", `${PORT}:8080`, IMAGE,
    ], { cwd: root }).toString().trim();

    try {
      const base = `http://127.0.0.1:${PORT}`;
      await waitForHealth(base);

      const res = await fetch(`${base}/process`, {
        method: "POST",
        headers: { "content-type": "audio/webm" },
        body: readFileSync(fixture),
      });

      assert.equal(res.status, 200);
      const inDur = Number(res.headers.get("x-input-duration"));
      const outDur = Number(res.headers.get("x-output-duration"));
      assert.ok(outDur > 1 && outDur < inDur - 0.5, `silence not trimmed (in ${inDur}, out ${outDur})`);

      const webm = new Uint8Array(await res.arrayBuffer());
      assert.deepEqual([...webm.slice(0, 4)], [0x1a, 0x45, 0xdf, 0xa3], "EBML magic");
      assert.ok(webm.length > 1000);
    } finally {
      spawnSync("docker", ["stop", cid], { stdio: "ignore" });
    }
  },
);
