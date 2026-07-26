#!/usr/bin/env bash
# Assemble the publishable npm package in ./dist from the web-target wasm (./pkg) plus
# the hand-written universal wrapper (packaging/*.ts). See CLAUDE.md "npm distribution".
#
# Layout produced:
#   dist/a_audio.js, a_audio_bg.wasm, a_audio.d.ts   (wasm-bindgen web target, copied)
#   dist/core.js, index.node.js, index.browser.js    (compiled wrapper + .d.ts)
#   dist/package.json                                 (conditional exports: node/browser)
#
# Prereq: `mise run build` has produced ./pkg (web target). This script is the body of
# `mise run build-npm`, which depends on `build`.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

[ -f pkg/a_audio.js ] || { echo "error: ./pkg not built — run 'mise run build' first" >&2; exit 1; }

rm -rf dist
mkdir dist

# 1. wasm-bindgen web-target output (the actual codec + glue).
cp pkg/a_audio.js pkg/a_audio_bg.wasm pkg/a_audio.d.ts dist/

# 2. wrapper sources + the package manifest (manifest must exist before tsc so that
#    "type": "module" drives nodenext resolution of the relative .js imports).
cp packaging/core.ts packaging/index.node.ts packaging/index.browser.ts dist/
cp packaging/package.dist.json dist/package.json

# 3. Compile the three wrapper modules in place to .js + .d.ts.
(cd dist && npx tsc core.ts index.node.ts index.browser.ts \
  --module nodenext --moduleResolution nodenext --target es2022 \
  --declaration --skipLibCheck --forceConsistentCasingInFileNames)

# 4. Drop the wrapper sources; keep a_audio.d.ts (types for the copied a_audio.js).
rm -f dist/core.ts dist/index.node.ts dist/index.browser.ts

# 5. Licenses + readme for the published package.
cp LICENSE-MIT LICENSE-APACHE THIRD_PARTY_LICENSES.html dist/
cp packaging/README.dist.md dist/README.md 2>/dev/null || true

echo "npm package staged in ./dist ($(du -sh dist | cut -f1))"
