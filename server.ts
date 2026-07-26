// HTTP service: accept an uploaded WebM, run Silero VAD, return the speech-only WebM.
// This is what the Docker container runs. A browser uploads with:
//   fetch("/process", { method: "POST", body: webmBlob })
//
// VAD tuning is accepted as query params on /process, e.g.:
//   /process?threshold=0.6&minSpeechMs=200&minSilenceMs=150&speechPadMs=50&bitrate=64000
// Any omitted param falls back to the Silero default.
//
//   node server.ts   (PORT env, default 8080; Node 24 runs .ts directly)

import http from "node:http";
import { vadTrimWebm, type VadTrimOptions } from "./js/pipeline.ts";

const PORT = Number(process.env.PORT ?? 8080);

async function readBody(req: http.IncomingMessage): Promise<Buffer> {
  const chunks: Buffer[] = [];
  for await (const chunk of req) chunks.push(chunk as Buffer);
  return Buffer.concat(chunks);
}

/** Read a finite numeric query param, or undefined if absent/invalid. */
function numParam(sp: URLSearchParams, name: string): number | undefined {
  const v = sp.get(name);
  if (v === null) return undefined;
  const n = Number(v);
  return Number.isFinite(n) ? n : undefined;
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", "http://localhost");

  if (req.method === "GET" && url.pathname === "/health") {
    res.writeHead(200, { "content-type": "text/plain" });
    res.end("ok");
    return;
  }

  if (req.method === "POST" && url.pathname === "/process") {
    try {
      const body = await readBody(req);
      if (body.length === 0) throw new Error("empty upload");

      const opts: VadTrimOptions = {
        threshold: numParam(url.searchParams, "threshold"),
        minSpeechMs: numParam(url.searchParams, "minSpeechMs"),
        minSilenceMs: numParam(url.searchParams, "minSilenceMs"),
        speechPadMs: numParam(url.searchParams, "speechPadMs"),
        bitrate: numParam(url.searchParams, "bitrate"),
      };

      const { webm, inputDurationSec, outputDurationSec } = vadTrimWebm(
        new Uint8Array(body),
        opts,
      );

      res.writeHead(200, {
        "content-type": "audio/webm",
        "x-input-duration": inputDurationSec.toFixed(3),
        "x-output-duration": outputDurationSec.toFixed(3),
      });
      res.end(Buffer.from(webm));
    } catch (err) {
      res.writeHead(400, { "content-type": "text/plain" });
      res.end(`error: ${err instanceof Error ? err.message : String(err)}`);
    }
    return;
  }

  res.writeHead(404, { "content-type": "text/plain" });
  res.end("not found");
});

server.listen(PORT, () => {
  console.log(`a-audio VAD service listening on :${PORT}`);
});
