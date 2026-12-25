import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";

function read(path: string): string {
  return readFileSync(path, "utf8");
}

const PUBLIC_NPM_PACKAGE_DIRS = ["packages/client"];
const PRIVATE_WORKSPACE_PACKAGE_DIRS = [
  "apps/web", "packages/protocol", "packages/core", "packages/design",
  "packages/react", "packages/design-web", "packages/devtools",
];
const PUBLIC_REPOSITORY_URL = "git+https://github.com/briannadoubt/Frick.git";

function workflowPackageDirs(workflow: string): string[] {
  const match = workflow.match(/package_dirs=\(\n(?<body>[\s\S]*?)\n\s*\)/);
  if (!match?.groups?.body) return [];
  return match.groups.body
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

function workflowActionUses(workflows: string): string[] {
  return Array.from(workflows.matchAll(/^\s*-?\s*uses:\s*([^\s#]+)/gm), (match) => match[1] ?? "");
}

function expectInOrder(source: string, snippets: string[]): void {
  let from = 0;
  for (const snippet of snippets) {
    const index = source.indexOf(snippet, from);
    expect(index, `Missing or out of order: ${snippet.trim()}`).toBeGreaterThanOrEqual(0);
    // Adjacent lines can share a newline.
    from = index + snippet.trimEnd().length;
  }
}

describe("release hardening", () => {
  test("npm pack dry-runs ignore lifecycle scripts and scrub publish tokens", () => {
    const source = read("scripts/release-dry-run.ts");

    expect(source).toContain("NPM_CONFIG_IGNORE_SCRIPTS");
    expect(source).toContain("NPM_TOKEN");
    expect(source).toContain("NODE_AUTH_TOKEN");
  });

  test("git-backed release scripts avoid shell-string execution", () => {
    const changelog = read("scripts/changelog.ts");
    const bumpVersion = read("scripts/bump-version.ts");

    expect(changelog).not.toContain("execSync");
    expect(bumpVersion).not.toContain("execSync");
    expect(changelog).toContain("execFileSync");
    expect(bumpVersion).toContain("execFileSync");
    expect(changelog).toContain("rev-parse");
    expect(bumpVersion).toContain("rev-parse");
  });

  test("generated artifact verification regenerates and gates the whole tracked tree", () => {
    const source = read("scripts/check-generated-artifacts.ts");

    // Runs the generators that (re)produce the TypeScript core generated files
    // (packages/core/src/generated/{bindings,errors}.ts) plus the native and
    // design artifacts.
    expect(source).toContain("schema:generate");
    expect(source).toContain("fixtures:generate");
    expect(source).toContain("design:generate");
    // Then fails on ANY generator-introduced tracked-file drift rather than a
    // hardcoded path allowlist, so generated output anywhere in the tree —
    // including the core generated files — is covered (FR-108).
    expect(source).toContain("status");
    expect(source).toContain("process.exit(1)");
  });

  test("GitHub workflows pin action SHAs and gate Android publishing to version tags", () => {
    const ci = read(".github/workflows/ci.yml");
    const publishAndroid = read(".github/workflows/publish-android.yml");
    const publishNpm = read(".github/workflows/publish-npm.yml");
    const publishSwift = read(".github/workflows/verify-swift.yml");
    const releaseAutotag = read(".github/workflows/release-autotag.yml");
    const workflows = `${ci}\n${publishAndroid}\n${publishNpm}\n${publishSwift}\n${releaseAutotag}`;

    expect(workflowActionUses(workflows).filter((use) => !/@[0-9a-f]{40}$/.test(use))).toEqual([]);
    expect(releaseAutotag).not.toContain("RELEASE_TAG_TOKEN");
    expect(releaseAutotag).toContain("actions: write");
    expect(releaseAutotag).toContain("contents: write");
    for (const workflow of [publishAndroid, publishNpm, publishSwift]) {
      expect(workflow).toContain("workflow_dispatch:");
      expect(workflow).toContain("if: ${{ startsWith(github.ref, 'refs/tags/') }}");
      expect(workflow).toContain("git merge-base --is-ancestor HEAD origin/main");
    }
    // Unified release: one bare semver tag triggers every publish workflow.
    expect(publishAndroid).toContain("if: ${{ startsWith(github.ref, 'refs/tags/') }}");
    expect(publishAndroid).toContain("'[0-9]+.[0-9]+.[0-9]+'");
    // The Android coordinate must equal the bare release tag.
    expect(publishAndroid).toContain('"${GITHUB_REF_NAME}" != "${frickVersion}"');
  });

  test("binary uploads are restricted to stable version tags on main", () => {
    const workflow = read(".github/workflows/cli-binaries.yml");
    const script = read("scripts/publish-binaries.sh");
    const [checks = "", publish = "", ...rest] = workflow.split("\n  publish:");
    expect(rest).toEqual([]);
    expect(workflowActionUses(workflow).filter((use) => !/@[0-9a-f]{40}$/.test(use))).toEqual([]);

    // Only a version tag push or an explicit dispatch can reach the publish job.
    expect(checks).toContain("push:\n    tags: ['*.*.*']\n  workflow_dispatch:\n");
    expect(checks).not.toContain("branches:");
    expect(checks).not.toContain("pull_request_target");

    // Build jobs run repository code, so they get no write access or release step.
    expect(checks).toContain("\npermissions:\n  contents: read\n");
    expect(checks).not.toMatch(/:\s*write\b|write-all/);
    expect(checks).not.toMatch(/github\.token|secrets\./);
    expect(checks).not.toMatch(/gh release|bash scripts\/publish-binaries\.sh/);
    expectInOrder(checks, [
      "bash scripts/check-install.sh",
      "./scripts/check-install.ps1",
      "uses: actions/upload-artifact@",
    ]);

    // The only write is contents, after every native build and install check passes.
    expect(publish).toContain("\n    needs: check\n    if: startsWith(github.ref, 'refs/tags/')\n");
    expect(publish.match(/\S+:\s*write\b|write-all/g)).toEqual(["contents: write"]);
    expect(workflow).not.toContain("continue-on-error");
    expect(publish).not.toContain("package-binaries");
    expect(publish.match(/publish-binaries\.sh|gh release/g)).toEqual(["publish-binaries.sh"]);
    // The tag pattern also matches prereleases, so these checks must run before publication.
    expectInOrder(publish, [
      "set -euo pipefail",
      '\n          [[ "$GITHUB_REF_NAME" =~ ^[0-9]+\\.[0-9]+\\.[0-9]+$ ]]\n',
      `\n          [[ "$GITHUB_REF_NAME" == "$(node -p "require('./packages/client/package.json').version")" ]]\n`,
      "\n          git merge-base --is-ancestor HEAD origin/main\n",
      '\n          [[ "$(git rev-parse "refs/tags/$GITHUB_REF_NAME^{commit}")" == "$GITHUB_SHA" ]]\n',
      'run: bash scripts/publish-binaries.sh "$GITHUB_REF_NAME" dist',
    ]);

    // The script repeats the stable tag check and never replaces an existing release.
    expectInOrder(script, [
      "set -euo pipefail",
      '[[ "$version" =~ ^[0-9]+\\.[0-9]+\\.[0-9]+$ && "$GITHUB_REF" == "refs/tags/$version" ]] || exit 1',
      '[[ "$(tr -d \'\\r\' <"$file.sha256")" == "$(sha256sum "$file")" ]] || exit 1',
      'gh release create "$version"',
      "--verify-tag",
    ]);
    expect(`${workflow}\n${script}`).not.toMatch(/--clobber|gh release (upload|edit|delete)/);
    expect(read(".github/workflows/ci.yml")).toContain("bash scripts/check-publish-binaries.sh");
  });

  test("Swift CI verifies the tagged root package without write credentials", () => {
    const publishSwift = read(".github/workflows/verify-swift.yml");
    expect(publishSwift).toContain("if: ${{ startsWith(github.ref, 'refs/tags/') }}");
    expect(publishSwift).toContain("'[0-9]+.[0-9]+.[0-9]+'");
    expect(publishSwift).toContain("contents: read");
    expect(publishSwift).toContain('check-swift-consumer.sh "$GITHUB_REF_NAME"');
    expect(publishSwift).not.toContain("--publish");
    expect(publishSwift).not.toContain("secrets.");
    expect(publishSwift).not.toContain("SWIFT_MIRROR_TOKEN");
    expect(publishSwift).not.toContain("x-access-token");
  });

  test("npm publishing uses trusted provenance on framework version tags", () => {
    const publishNpm = read(".github/workflows/publish-npm.yml");

    expect(publishNpm).toContain("tags:");
    expect(publishNpm).toContain("'[0-9]+.[0-9]+.[0-9]+'");
    expect(publishNpm).toContain("id-token: write");
    expect(publishNpm).toContain("contents: read");
    expect(publishNpm).not.toContain("NPM_TOKEN");
    expect(publishNpm).not.toContain("NODE_AUTH_TOKEN");
    // pnpm version comes from packageManager (package.json), not an explicit input.
    expect(publishNpm).not.toContain("version: 10.0.0");
    expect(publishNpm).toContain("pnpm install --frozen-lockfile --ignore-scripts");
    expect(publishNpm).toContain("semverPattern");
    expect(publishNpm).toContain("pnpm --dir \"${package_dir}\" pack");
    expect(publishNpm).toContain("Array.isArray(parsed) ? parsed[0] : parsed");
    expect(publishNpm).toContain('npm publish "${tarball}" --provenance --access public');
    expect(publishNpm).toContain("Verify npm release tag");
    expect(publishNpm).toContain("must point at a commit on origin/main");
    expect(publishNpm).toContain("publishConfig.provenance");
    expect(publishNpm).toContain("EXPECTED_REPOSITORY_URL");
  });

  test("publishable npm packages opt in to provenance metadata", () => {
    for (const packageDir of PUBLIC_NPM_PACKAGE_DIRS) {
      const manifest = JSON.parse(read(`${packageDir}/package.json`)) as {
        private?: boolean;
        publishConfig?: { access?: string; provenance?: boolean };
        repository?: { type?: string; url?: string; directory?: string };
      };

      expect(manifest.private).not.toBe(true);
      expect(manifest.publishConfig?.access).toBe("public");
      expect(manifest.publishConfig?.provenance).toBe(true);
      expect(manifest.repository).toEqual({
        type: "git",
        url: PUBLIC_REPOSITORY_URL,
        directory: packageDir,
      });
    }
  });

  test("npm publish workflow package list matches the public TypeScript package set", () => {
    const publishNpm = read(".github/workflows/publish-npm.yml");

    expect(workflowPackageDirs(publishNpm)).toEqual(PUBLIC_NPM_PACKAGE_DIRS);
    for (const packageDir of PRIVATE_WORKSPACE_PACKAGE_DIRS) {
      expect(publishNpm).not.toContain(packageDir);
      expect(JSON.parse(read(`${packageDir}/package.json`)).private).toBe(true);
    }
  });

  test("Android version bump tags match the publish workflow guard", () => {
    const source = read("scripts/bump-version.ts");

    expect(source).toContain('tagPrefix: "android-v"');
    expect(source).toContain("frickVersionLine");
    expect(source).toContain('val frickVersion = "${next}"');
  });

  test("Gradle wrapper distribution is checksum-pinned", () => {
    const properties = read("apps/android/gradle/wrapper/gradle-wrapper.properties");

    expect(properties).toContain("validateDistributionUrl=true");
    expect(properties).toMatch(/^distributionSha256Sum=[0-9a-f]{64}$/m);
  });

  test("Android lint does not fail builds on volatile latest-version detectors", () => {
    const modules = [
      "apps/android/app/build.gradle.kts",
      "apps/android/frick/build.gradle.kts",
      "apps/android/design/build.gradle.kts",
      "apps/android/frick-compose/build.gradle.kts",
    ];

    for (const module of modules) {
      const source = read(module);
      expect(source).toContain('disable += "AndroidGradlePluginVersion"');
      expect(source).toContain('disable += "NewerVersionAvailable"');
    }
  });

  test("current WebSocket clients do not put session tokens in URLs", () => {
    const runtime = read("packages/core/src/runtime.ts");
    const swiftSocket = read("packages/swift/Sources/FrickSwift/FrickSyncSocket.swift");
    const androidSocket = read("apps/android/frick/src/main/java/dev/frick/client/FrickSyncSocket.kt");

    expect(runtime).not.toContain('searchParams.set("sessionToken"');
    expect(swiftSocket).not.toContain('queryItems = [URLQueryItem(name: "sessionToken"');
    expect(androidSocket).not.toContain("?sessionToken=");
    expect(runtime).toContain("sessionToken: this.#sessionToken");
    expect(swiftSocket).toContain('(.string("sessionToken"), .string(sessionToken))');
    expect(androidSocket).toContain('put("sessionToken", token)');
  });

  test("server WebSocket auth does not accept session tokens from URLs", () => {
    // The Rust gateway (crates/frick-server) is the server now: connect-time
    // auth reads the Authorization bearer header (or the Hello frame token),
    // never the URL query string.
    const gateway = read("crates/frick-server/src/gateway.rs");
    const contract = read("docs/cross-platform-client-contract.md");
    const changelog = read("CHANGELOG.md");

    expect(gateway).not.toContain('"sessionToken"');
    expect(gateway).not.toContain("query");
    expect(gateway).toContain("bearer_token(&headers)");
    expect(contract).toContain(
      "The server does not authenticate `sessionToken` values from the WebSocket URL query string.",
    );
    expect(`${contract}\n${changelog}`).not.toContain("server still accepts");
    expect(`${contract}\n${changelog}`).not.toContain("legacy `sessionToken` query");
  });

  test("dev dashboard CSP no longer depends on inline script or style", () => {
    const html = read("apps/dev-dashboard/index.html");
    const server = read("apps/dev-dashboard/serve.mjs");

    expect(html).not.toContain("<style>");
    expect(html).not.toContain("<script>");
    expect(server).not.toContain("'unsafe-inline'");
    expect(server).toContain("\"script-src-attr 'none'\"");
    expect(server).toContain("\"style-src-attr 'none'\"");
  });
});
