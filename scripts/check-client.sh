#!/usr/bin/env bash
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pnpm pack:client "$tmp"
cd "$tmp"
echo '{"private":true,"type":"module"}' >package.json
install_deps() {
  npm install --ignore-scripts --prefer-offline --no-audit --no-fund "$@"
}
install_deps ./fricken-client-*.tgz
test "$(ls node_modules/@fricken)" = client
test ! -d node_modules/react
node --input-type=module <<'JS'
import assert from "node:assert/strict";
import { FrickClient } from "@fricken/client";
import { sha256Hex } from "@fricken/client/protocol";
assert.equal(typeof FrickClient, "function");
assert.equal(typeof sha256Hex, "function");
for (const sub of ["tokens", "analytics", "telemetry", "errors"]) {
  await import("@fricken/client/" + sub);
}
JS
install_deps typescript@5.9.3 @types/node@24 vite@7
cat > runtime.ts <<'TS'
import { FrickClient } from "@fricken/client";
import { foundationSchema } from "@fricken/client/protocol";
console.log(FrickClient, foundationSchema);
TS
node_modules/.bin/tsc --noEmit --strict --target es2022 --module nodenext runtime.ts
cat > build.mjs <<'JS'
import { build } from "vite";
import assert from "node:assert/strict";
const ui = process.argv[2] === "ui";
const result = await build({ build: { write: false, rollupOptions: { input: ui ? "ui.ts" : "runtime.ts" } } });
const chunks = result.output.filter(file => file.type === "chunk");
const modules = chunks.flatMap(chunk => Object.keys(chunk.modules));
assert(modules.some(id => id.includes("/client/dist/core/")));
assert(!modules.some(id => id.includes("browser-external") || id.endsWith("/signing.js")));
for (const part of ["/react/", "/devtools/", "/design-web/"]) {
  assert.equal(modules.some(id => id.includes(part)), ui, part);
}
assert.equal(result.output.some(file => file.fileName.endsWith(".css")), ui);
JS
node build.mjs
install_deps react@19 react-dom@19 @types/react@19 @types/react-dom@19 lucide-react@0.556.0
cat > ui.ts <<'TS'
import "./runtime.js";
import { FrickProvider } from "@fricken/client/react";
import { FrickDevtools } from "@fricken/client/devtools";
import { Text } from "@fricken/client/design";
import { frickDesignDefinition } from "@fricken/client/tokens";
console.log(FrickProvider, FrickDevtools, Text, frickDesignDefinition);
TS
node_modules/.bin/tsc --noEmit --strict --target es2022 --module esnext --moduleResolution bundler --customConditions browser ui.ts
# Repeat with UI peers installed so unused features cannot enter the root bundle.
node build.mjs
node build.mjs ui
node --input-type=module <<'JS'
import assert from "node:assert/strict";
import { createElement } from "react";
import { renderToString } from "react-dom/server";
import { FrickProvider, useFrick } from "@fricken/client/react";
import { FrickClient } from "@fricken/client";
function Probe() {
  assert(useFrick() instanceof FrickClient);
  return "connected";
}
assert.equal(renderToString(createElement(FrickProvider, {}, createElement(Probe))), "connected");
JS
echo "Single-package Node, React and browser checks passed"
