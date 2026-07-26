# WebM -> Silero VAD -> WebM service.
#
# Everything runs in a SINGLE WASM module: decode (libopus), Silero VAD (tract, model
# embedded), muxing, and Opus encode (libopus) are all compiled into pkg-node — libopus
# is linked straight into the Rust module (build.rs), so there is no second module and
# the PCM never crosses a boundary. No npm dependencies, no model file.
#
# Build prerequisite (run on the host first — produces the artifact the image copies):
#   mise run build-node       # -> pkg-node/  (Rust WASM: decode + VAD + muxer + libopus)
#
#   docker build -t a-audio-vad .
#   docker run --rm -p 8080:8080 a-audio-vad
#   # then: curl --data-binary @clip.webm -H 'content-type: audio/webm' localhost:8080/process -o out.webm
#
# node:24-slim runs the .ts sources directly via Node's native type stripping — no
# build/emit step and no npm install; the service has no runtime deps.
FROM node:24-slim

WORKDIR /app

# App code (TypeScript, run directly) + prebuilt WASM artifact. No `npm install`.
COPY package.json server.ts ./
COPY js ./js
COPY pkg-node ./pkg-node

ENV PORT=8080
EXPOSE 8080
CMD ["node", "server.ts"]
