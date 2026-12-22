//! Inline templates for the **optional TypeScript surface** (ported from
//! `apps/cli/src/templates/`).
//!
//! Post-cutover (FR-263) the canonical authoring scaffold is a Rust crate (see
//! [`crate::init_templates`]); these renderers emit the secondary,
//! non-authoritative TypeScript files (`package.json`, `tsconfig.json`,
//! `src/schema.ts`, `src/server.ts`, …) that `frick init` also lays down and
//! that `frick scaffold object|stream|projection` grows. They are NOT the
//! source of truth.
//!
//! Each renderer returns the exact file contents the TS templates produce for
//! the same `{appName, port, version}` — the JSON files are emitted via
//! `serde_json::to_string_pretty` (2-space indent) plus a trailing newline,
//! matching `JSON.stringify(body, null, 2) + "\n"`.

use serde_json::json;

/// Template variables (`TemplateVariables` in TS).
#[derive(Debug, Clone)]
pub struct TemplateVariables {
    /// Include the React starter.
    pub react: bool,
    /// Application name (package name + schema identity).
    pub app_name: String,
    /// Default server port.
    pub port: u32,
    /// Version string.
    pub version: String,
}

fn pretty_json(value: &serde_json::Value) -> String {
    format!(
        "{}\n",
        serde_json::to_string_pretty(value).unwrap_or_default()
    )
}

/// JSON-encode a string literal (always succeeds for `&str`).
fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

/// `package.json` (`templates/package.json.ts`).
#[must_use]
pub fn render_package_json(vars: &TemplateVariables) -> String {
    let mut body = json!({
        "name": vars.app_name,
        "version": vars.version,
        "private": true,
        "type": "module",
        "scripts": {
            "dev": "cargo run --quiet -- serve",
            "build": "cargo run --quiet && tsc",
            "test": "cargo run --quiet && vitest run --root . --dir tests"
        },
        "dependencies": {
            "@fricken/core": env!("CARGO_PKG_VERSION"),
            "@fricken/protocol": env!("CARGO_PKG_VERSION")
        },
        "devDependencies": {
            "@types/node": "^24.10.0",
            "tsx": "^4.21.0",
            "typescript": "^5.9.3",
            "vitest": "^4.0.8"
        }
    });
    if vars.react {
        body["dependencies"]["@fricken/react"] = json!(env!("CARGO_PKG_VERSION"));
        for name in ["react", "react-dom"] {
            body["dependencies"][name] = json!("^19.2.0");
        }
        for name in ["@types/react", "@types/react-dom"] {
            body["devDependencies"][name] = json!("^19.2.0");
        }
        body["devDependencies"]["vite"] = json!("^7.3.0");
        body["devDependencies"]["playwright"] = json!("1.58.2");
        body["scripts"]["web"] = json!("vite");
        body["scripts"]["build"] = json!("cargo run --quiet && tsc && vite build");
        body["scripts"]["test:browser"] = json!("node tests/browser.mjs");
    }
    pretty_json(&body)
}

/// `tsconfig.json` (`templates/tsconfig.json.ts`).
#[must_use]
pub fn render_tsconfig_json(vars: &TemplateVariables) -> String {
    let mut body = json!({
        "compilerOptions": {
            "target": "ES2022",
            "module": "ESNext",
            "moduleResolution": "Bundler",
            "strict": true,
            "esModuleInterop": true,
            "skipLibCheck": true,
            "forceConsistentCasingInFileNames": true,
            "resolveJsonModule": true,
            "declaration": true,
            "outDir": "dist",
            "rootDir": "."
        },
        "include": ["src/**/*.ts"],
        "exclude": ["node_modules", "dist", "tests"]
    });
    if vars.react {
        body["compilerOptions"]["jsx"] = json!("react-jsx");
        body["include"] = json!(["src/**/*.ts", "web/**/*.tsx"]);
    }
    pretty_json(&body)
}

/// `frick.config.json` (`templates/frick.config.json.ts`).
#[must_use]
pub fn render_frick_config_json(vars: &TemplateVariables) -> String {
    let body = json!({
        "appName": vars.app_name,
        "port": vars.port,
        "env": "development"
    });
    pretty_json(&body)
}

/// Re-export the canonical schema emitted by the app's Rust generator.
#[must_use]
pub fn render_schema_ts(_vars: &TemplateVariables) -> String {
    "export { schema } from \"../generated/typescript/bindings.js\";\n".to_string()
}

/// `src/server.ts` (`templates/server.ts.ts`). Contains the
/// `// frick:projections:imports` / `// frick:projections:register` markers
/// consumed by `frick scaffold projection`.
///
/// Post-cutover this module is *data only*: the backend runs as the standalone
/// Rust `frick-server` binary (see README.md), so the file exports the app's
/// schema + projection registry rather than booting an embedded TS server.
#[must_use]
pub fn render_server_ts(_vars: &TemplateVariables) -> String {
    "/**\n\
 * App definition consumed by the standalone `frick-server` binary (see\n\
 * README.md). The backend is the Rust `frick-server`, NOT an embedded TS\n\
 * server — this module is the app schema plus its projection registry.\n\
 */\n\
import { schema } from \"./schema.js\";\n\
\n\
// frick:projections:imports\n\
\n\
export const app = {\n\
  schema,\n\
  projections: [\n\
    // frick:projections:register\n\
  ] as const,\n\
};\n"
        .to_string()
}

/// `tests/smoke.test.ts` (`templates/smoke.test.ts.ts`). Post-cutover this
/// validates the scaffold schema rather than booting a server (the embedded TS
/// server was removed — the backend is the standalone `frick-server` binary).
#[must_use]
pub fn render_smoke_test_ts(vars: &TemplateVariables) -> String {
    let app_name = json_string(&vars.app_name);
    format!(
        "import {{ describe, expect, it }} from \"vitest\";\n\
import {{ validateSchema }} from \"@fricken/protocol\";\n\
import {{ schema }} from \"../src/schema.js\";\n\
\n\
describe(\"smoke\", () => {{\n\
  it(\"has a valid scaffold schema\", () => {{\n\
    expect(() => validateSchema(schema)).not.toThrow();\n\
  }});\n\
\n\
  it(\"uses the app name as its schemaId\", () => {{\n\
    expect(schema.schemaId).toBe({app_name});\n\
  }});\n\
}});\n"
    )
}
// NOTE: The project `README.md` is no longer rendered here. `frick init`
// scaffolds a Rust authoring crate as the source of truth and emits the
// authoring-loop README via `crate::init_templates::render_readme_md`. These
// TS templates remain only for the optional, non-authoritative TypeScript
// surface that `frick scaffold` grows.
