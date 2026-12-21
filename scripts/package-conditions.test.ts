import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";
import ts from "typescript";
import { expect, test } from "vitest";

// Use package self-references to exercise the built exports map, bypassing
// Vitest's own module resolution and the monorepo's ambient Node types.
test.each([
  ["protocol", "foundationSchema", "signSchemaArtifact"],
  ["design", "lintComponentStyles", "lintComponentStyleFile"],
])("%s exposes Node helpers only to Node consumers", (pkg, shared, helper) => {
  const cwd = resolve("packages", pkg);
  const name = "@fricken/" + pkg;
  for (const browser of [true, false]) {
    const output = execFileSync(process.execPath, [
      ...(browser ? ["--conditions=browser"] : []),
      "--input-type=module", "-e",
      `import * as api from "${name}"; console.log(JSON.stringify(Object.keys(api)))`,
    ], { cwd, encoding: "utf8" });
    const keys = JSON.parse(output);
    expect(keys).toContain(shared);
    expect(keys.includes(helper)).toBe(!browser);

    const declaration = ts.resolveModuleName(
      name, join(cwd, "consumer.mts"),
      {
        module: browser ? ts.ModuleKind.ESNext : ts.ModuleKind.NodeNext,
        moduleResolution: browser ? ts.ModuleResolutionKind.Bundler : ts.ModuleResolutionKind.NodeNext,
      },
      ts.sys, undefined, undefined, ts.ModuleKind.ESNext,
    ).resolvedModule;
    expect(declaration?.resolvedFileName).toMatch(browser ? /\/browser\.d\.ts$/ : /\/index\.d\.ts$/);
  }
});
