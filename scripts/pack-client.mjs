// Assemble an isolated candidate from the public entry points of built modules.
// Do not publish or modify any of the existing workspace packages.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const modules = {
  core: ".",
  protocol: "./protocol",
  react: "./react",
  design: "./tokens",
  "design-web": "./design",
  devtools: "./devtools",
};
const name = "@fricken/client";
const root = fileURLToPath(new URL("../packages/", import.meta.url));
const specs = Object.entries(modules).map(([dir, subpath]) => ({
  dir, subpath, pkg: JSON.parse(readFileSync(join(root, dir, "package.json"), "utf8")),
}));
const core = specs[0].pkg;
const manifest = {
  name, version: core.version, type: "module", license: core.license,
  exports: {}, dependencies: {}, peerDependencies: {}, peerDependenciesMeta: {},
};
const destination = resolve(process.argv[2] ?? "dist");
const stage = mkdtempSync(join(tmpdir(), "frick-client-"));
const copied = new Set();

function copy(dir, path) {
  path = posix.normalize(path);
  if (path.startsWith("../") || path.startsWith("/") || !/\.(js|d\.ts|css)$/.test(path)) {
    throw new Error(`Unexpected dependency in ${dir}: ${path}`);
  }
  const output = join(stage, dir, path);
  if (copied.has(output)) return;
  copied.add(output);
  let source = readFileSync(join(root, dir, path), "utf8");
  if (!path.endsWith(".css")) {
    // Preserve self-references so Node and bundlers select the same conditional
    // exports as external consumers. Include the protocol generator's default.
    source = source.replace(/(["'])@fricken\/([\w-]+)(\/[^"']*)?\1/g, (_, quote, key, suffix = "") => {
      if (!Object.hasOwn(modules, key)) throw new Error(`Unknown Frick import: ${key}`);
      return quote + name + modules[key].slice(1) + suffix + quote;
    });
    for (const { fileName } of ts.preProcessFile(source, true, true).importedFiles) {
      if (!fileName.startsWith(".")) continue;
      const target = path.endsWith(".d.ts") ? fileName.replace(/\.js$/, ".d.ts") : fileName;
      copy(dir, posix.join(posix.dirname(path), target));
    }
  }
  mkdirSync(dirname(output), { recursive: true });
  writeFileSync(output, source);
}

function entry(dir, value) {
  if (typeof value === "string") {
    copy(dir, value);
    return "./dist/" + posix.join(dir, value);
  }
  return Object.fromEntries(Object.entries(value).map(([key, child]) => [key, entry(dir, child)]));
}

try {
  for (const { dir, subpath, pkg } of specs) {
    if (pkg.version !== core.version) throw new Error(`Version mismatch in ${dir}`);
    for (const [key, value] of Object.entries(pkg.exports)) {
      const target = subpath + key.slice(1);
      if (manifest.exports[target]) throw new Error(`Duplicate export: ${target}`);
      manifest.exports[target] = entry(dir, value);
    }
    for (const [dep, range] of Object.entries(pkg.dependencies ?? {})) {
      if (dep.startsWith("@fricken/")) continue;
      const group = dep === "lucide-react" ? manifest.peerDependencies : manifest.dependencies;
      group[dep] = range;
    }
    Object.assign(manifest.peerDependencies, pkg.peerDependencies, pkg.optionalDependencies);
  }
  for (const peer of Object.keys(manifest.peerDependencies)) {
    manifest.peerDependenciesMeta[peer] = { optional: true };
  }
  const client = join(root, "client");
  const declared = JSON.parse(readFileSync(join(client, "package.json"), "utf8"));
  for (const [key, value] of Object.entries(manifest)) {
    assert.deepEqual(declared[key], value, `Client ${key} differs from internal modules`);
  }
  assert(specs.every(({ pkg }) => pkg.private), "Client implementation modules must be private");
  const dist = join(client, "dist");
  rmSync(dist, { recursive: true, force: true });
  cpSync(stage, dist, { recursive: true });
  if (process.argv[2] !== "--build-only") {
    mkdirSync(destination, { recursive: true });
    execFileSync("pnpm", ["pack", "--pack-destination", destination], {
      cwd: client, env: { ...process.env, NPM_CONFIG_IGNORE_SCRIPTS: "true" }, stdio: "inherit",
    });
  }
} finally {
  rmSync(stage, { recursive: true, force: true });
}
