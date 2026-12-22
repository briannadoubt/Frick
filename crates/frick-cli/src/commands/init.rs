//! `frick init <directory>` — the canonical Rust-DSL app-authoring scaffold
//! (FR-263).
//!
//! Post-cutover the backend is the Rust `frick-server`, which loads a
//! serialized [`FrickSchema`] JSON via `FRICK_SCHEMA_PATH`. The epic decided
//! schemas are **authored in a Rust DSL** (the `frick-schema` builder) with
//! TS/Swift/Kotlin as codegen targets, so `frick init` scaffolds a small,
//! buildable Rust binary crate that is the source of truth:
//!
//! - `Cargo.toml` — a standalone binary crate depending on `frick-schema` +
//!   `frick-codegen`.
//! - `src/main.rs` — defines the app schema with [`SchemaBuilder`] and, on
//!   `cargo run`, EXPORTS `schema.json` (for the standalone server) and
//!   GENERATES the Swift/Kotlin/TypeScript client SDKs into `generated/`.
//! - `README.md` — documents the authoring loop.
//! - `.gitignore` — ignores build output + generated artifacts.
//!
//! The authoring loop is: edit `src/main.rs` → `cargo run` → `schema.json` +
//! client SDKs → run `frick-server` with `FRICK_SCHEMA_PATH=schema.json`.
//!
//! A TypeScript schema/client surface (`package.json`, `src/schema.ts`,
//! `src/server.ts`, …) is *also* scaffolded as a secondary, optional surface
//! that `frick scaffold object|stream|projection` can grow — but it is NOT the
//! source of truth; the Rust crate is.
//!
//! Refuses (exit 3) to overwrite any existing file.
//!
//! DEVIATIONS:
//!  - `pnpm install` is never spawned (the Rust CLI has no pnpm dependency); we
//!    refuse explicit installation requests. `--no-install` reports
//!    `{skipped: true}` exactly like the TS.
//!  - `--agents` installs local guidance and metadata without external packages.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::argv::{FlagValue, ParsedArgs};
use crate::errors::{CliError, EXIT_OK};
use crate::init_templates::{
    CrateDeps, InitVariables, crate_name_from, render_cargo_toml, render_gitignore, render_main_rs,
    render_readme_md,
};
use crate::mcp_config::{McpClientOptions, create_mcp_client_config};
use crate::output::Output;
use crate::paths::repo_root;
use crate::templates::{
    TemplateVariables, render_frick_config_json, render_package_json, render_schema_ts,
    render_server_ts, render_smoke_test_ts, render_tsconfig_json,
};

#[allow(clippy::struct_excessive_bools)]
struct InitOptions {
    directory: PathBuf,
    app_name: String,
    port: u32,
    version: String,

    skip_schema_check: bool,
    settings: Value,
    extra_files: Vec<(&'static str, String)>,
    mcp: bool,
    /// How the scaffolded Rust crate wires its `frick-*` dependencies.
    crate_deps: CrateDeps,
    /// Whether to also scaffold the optional TypeScript surface (default true).
    typescript: bool,
}

fn read_options(parsed: &ParsedArgs) -> Result<InitOptions, CliError> {
    let Some(directory) = parsed.positional(0) else {
        return Err(CliError::usage_with(
            "frick init requires a target <directory>",
            json!({
                "usage": "frick init <directory> [--check] [--dev] [--name <name>] [--port <port>] [--version <ver>] [--no-install] [--clients typescript,react,swiftui,android|none] [--storage sqlite|postgres] [--auth password|demo] [--features items,mcp] [--crate-deps git|path|version] [--no-typescript] [--agents all|codex,claude,cursor] [--mcp]"
            }),
        ));
    };
    let resolved = resolve_dir(directory);

    let app_name = match parsed.flag_str("name") {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => resolved
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };

    let mut port: u32 = 4099;
    if let Some(port_flag) = parsed.flag_str("port") {
        match port_flag.parse::<u16>() {
            Ok(value) => port = u32::from(value),
            _ => {
                return Err(CliError::usage_with(
                    "--port must be an integer in [0, 65535]",
                    json!({"field":"--port"}),
                ));
            }
        }
    }

    let version = match parsed.flag_str("version") {
        Some(value) if !value.is_empty() => value.to_string(),
        _ => "0.1.0".to_string(),
    };

    if parsed.flag_truthy("install") {
        return Err(CliError::failure(
            "cli.unsupported",
            "Run frick init without --install, then run pnpm install in the app directory",
        ));
    }
    let skip_schema_check = parsed.flag_bool_present("skip-schema-check");

    semver::Version::parse(&version)
        .map_err(|_| CliError::usage("--version must be a semantic version"))?;
    let crate_deps = resolve_crate_deps(parsed)?;
    // The TS surface is scaffolded by default; `--no-typescript` skips it.
    let typescript = !(parsed.flag_bool_present("no-typescript")
        || parsed.flag_str("typescript") == Some("false")
        || matches!(parsed.flags.get("typescript"), Some(FlagValue::Bool(false))));

    let mut starter = parsed.clone();
    if parsed.flag_bool_present("dev") {
        if parsed.flag_present("no-install") || parsed.flag_present("skip-schema-check") {
            return Err(CliError::usage(
                "--dev requires installation and schema checks",
            ));
        }
        if typescript && !parsed.flag_present("clients") {
            starter
                .flags
                .insert("clients".into(), FlagValue::Str("react".into()));
        }
    }
    let settings = super::starter::settings(&starter, &app_name, port, typescript)?;
    let typescript = settings["clients"]
        .as_array()
        .is_some_and(|items| items.iter().any(|v| v == "typescript" || v == "react"));
    let mcp = settings["features"]
        .as_array()
        .is_some_and(|features| features.contains(&json!("mcp")));
    let mut extra_files =
        super::agents::files(parsed.flag_str("agents"), &app_name, port, typescript)?;
    extra_files.extend(super::starter::files(&settings));
    Ok(InitOptions {
        settings,
        directory: resolved,
        app_name,
        port,
        version,

        skip_schema_check,
        extra_files,
        mcp,
        crate_deps,
        typescript,
    })
}

/// Decide how the scaffolded crate depends on `frick-schema` / `frick-codegen`.
///
/// Use the framework release independently of the app schema version.
fn resolve_crate_deps(parsed: &ParsedArgs) -> Result<CrateDeps, CliError> {
    let local = parsed.flag_present("crates-dir");
    let mode = parsed
        .flag_str("crate-deps")
        .unwrap_or(if local { "path" } else { "git" });
    if local && mode != "path" {
        return Err(CliError::usage("--crates-dir requires path dependencies"));
    }
    match mode {
        "git" => Ok(CrateDeps::Git),
        "version" => Ok(CrateDeps::Version(env!("CARGO_PKG_VERSION").to_string())),
        other if other.starts_with("version=") => {
            let version = semver::Version::parse(&other["version=".len()..])
                .map_err(|_| CliError::usage("Expected version=<semver>"))?;
            Ok(CrateDeps::Version(version.to_string()))
        }
        "path" => {
            let crates_dir = parsed
                .flag_str("crates-dir")
                .map_or_else(|| repo_root().join("crates"), PathBuf::from);
            Ok(CrateDeps::Path(crates_dir.to_string_lossy().into_owned()))
        }
        other => Err(CliError::usage(format!(
            "--crate-deps must be 'git', 'path' or 'version[=<ver>]', got {other:?}"
        ))),
    }
}

fn resolve_dir(directory: &str) -> PathBuf {
    let path = Path::new(directory);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn write_file_fresh(path: &Path, body: &str, created: &mut Vec<String>) -> Result<(), CliError> {
    if path.exists() {
        return Err(CliError::refused_with(
            format!("Refusing to overwrite existing file: {}", path.display()),
            json!({ "path": path.to_string_lossy() }),
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| CliError::failure("cli.io", format!("mkdir failed: {err}")))?;
    }
    fs::File::create_new(path)
        .and_then(|mut file| file.write_all(body.as_bytes()))
        .map_err(|err| CliError::failure("cli.io", format!("write failed: {err}")))?;
    created.push(path.to_string_lossy().into_owned());
    Ok(())
}

/// Write the canonical Rust-DSL authoring crate (the source of truth).
fn write_rust_scaffold(
    dir: &Path,
    init_vars: &InitVariables,
    created: &mut Vec<String>,
) -> Result<(), CliError> {
    write_file_fresh(
        &dir.join("Cargo.toml"),
        &render_cargo_toml(init_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join("src").join("main.rs"),
        &render_main_rs(init_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join(".gitignore"),
        &render_gitignore(init_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join("README.md"),
        &format!(
            "{}{}\n## Local accounts\n\nRun `python3 .frick/local.py --check` to build the app, test two development accounts and shut down. Omit `--check` to keep the server running. PostgreSQL uses a disposable Docker container. Local credentials and SQLite data live under `.frick/local/`. Never commit that directory. Deployment inputs are in `.frick/deploy.json`.\n",
            if init_vars.react {
                concat!(include_str!("../starter/shared.md"), "\n")
            } else {
                ""
            },
            render_readme_md(init_vars)
        ),
        created,
    )?;
    Ok(())
}

/// Write the optional TypeScript surface (`frick scaffold` grows these). The
/// Rust crate remains the source of truth; these are a generated/scaffoldable
/// convenience, not authoritative.
fn write_typescript_surface(
    dir: &Path,
    ts_vars: &TemplateVariables,
    created: &mut Vec<String>,
) -> Result<(), CliError> {
    write_file_fresh(
        &dir.join("package.json"),
        &render_package_json(ts_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join("tsconfig.json"),
        &render_tsconfig_json(ts_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join("frick.config.json"),
        &render_frick_config_json(ts_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join("src").join("schema.ts"),
        &render_schema_ts(ts_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join("src").join("server.ts"),
        &render_server_ts(ts_vars),
        created,
    )?;
    write_file_fresh(
        &dir.join("tests").join("smoke.test.ts"),
        &render_smoke_test_ts(ts_vars),
        created,
    )?;
    Ok(())
}

fn validate_starter(opts: &InitOptions, init_vars: &InitVariables) -> Result<Value, CliError> {
    let schema_record = if opts.skip_schema_check {
        json!({ "ok": true, "skipped": true })
    } else {
        let schema = crate::starter_schema::starter_schema(
            &opts.app_name,
            &init_vars.schema_id,
            &opts.version,
            &init_vars.schema_hash(),
        )
        .map_err(|error| CliError::failure("schema.invalid", error.to_string()))?;
        json!({ "ok": true, "schemaId": schema.schema_id, "schemaHash": schema.hash })
    };

    Ok(schema_record)
}

// Inspect PATH without executing any tools from an untrusted working directory.
fn available(name: &str) -> bool {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|dir| {
        if !dir.is_absolute() {
            return false;
        }
        #[cfg(windows)]
        let name = format!("{name}.exe");
        let Ok(meta) = dir.join(name).metadata() else {
            return false;
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.is_file() && meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        meta.is_file()
    })
}

fn check_local_start(opts: &InitOptions) -> Result<Value, CliError> {
    let mut tools = vec!["cargo", "python3", "frick-server"];
    if opts.typescript {
        tools.extend(["node", "pnpm"]);
    }
    if opts.settings["storage"] == "postgres" {
        tools.push("docker");
    }
    let missing: Vec<_> = tools
        .iter()
        .filter(|name| !available(name))
        .copied()
        .collect();
    let port = match std::env::var("FRICK_PORT") {
        Ok(value) => value
            .parse::<u16>()
            .map_err(|_| CliError::usage("FRICK_PORT must be 0-65535"))?,
        Err(_) => u16::try_from(opts.port).map_err(|_| CliError::usage("Invalid port"))?,
    };
    let port_available = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_ok();
    let local_env = matches!(
        std::env::var("FRICK_ENV").as_deref(),
        Ok("development" | "test") | Err(std::env::VarError::NotPresent)
    );
    let mut fixes = Vec::new();
    if !missing.is_empty() {
        fixes.push(format!(
            "Install {} and add them to PATH",
            missing.join(", ")
        ));
    }
    let requires_fixed_port = opts.mcp
        || ["swiftui", "android"]
            .iter()
            .any(|client| super::starter::selected(&opts.settings, client));
    if requires_fixed_port && u32::from(port) != opts.port {
        fixes.push(
            "Unset FRICK_PORT and choose a matching fixed --port for native clients or MCP"
                .to_owned(),
        );
    }
    if !port_available && requires_fixed_port {
        fixes.push(format!(
            "Port {port} is unavailable. Choose a free fixed --port"
        ));
    } else if !port_available {
        fixes.push(format!(
            "Port {port} is unavailable. Set FRICK_PORT=0 to select a free port"
        ));
    }
    if !local_env {
        fixes.push("Use FRICK_ENV=development for local services".to_owned());
    }
    let result = json!({"ok": fixes.is_empty(), "command":"frick init --check",
        "directory":opts.directory, "requiredTools":tools, "missingTools":missing,
        "port":port, "portAvailable":port_available, "localEnvironment":local_env,
        "fixes":fixes, "filesWritten":false});
    if !fixes.is_empty() {
        return Err(CliError::failure_with(
            "init.prerequisites",
            fixes.join(". "),
            result,
        ));
    }
    Ok(result)
}

fn check_destination(opts: &InitOptions) -> Result<(), CliError> {
    let dir = &opts.directory;
    let mut targets = vec!["Cargo.toml", "src/main.rs", ".gitignore", "README.md"];
    if opts.typescript {
        targets.extend([
            "package.json",
            "tsconfig.json",
            "frick.config.json",
            "src/schema.ts",
            "src/server.ts",
            "tests/smoke.test.ts",
        ]);
    }
    targets.extend(opts.extra_files.iter().map(|(name, _)| *name));
    if dir.is_symlink() || dir.ancestors().any(|p| p.exists() && !p.is_dir()) {
        return Err(CliError::refused_with(
            "Choose a directory outside existing files and avoid a symlink destination",
            json!({"path":dir}),
        ));
    }
    for target in targets {
        let path = dir.join(target);
        if path.symlink_metadata().is_ok()
            || path
                .ancestors()
                .skip(1)
                .take_while(|p| *p != dir)
                .any(|p| p.is_symlink() || (p.exists() && !p.is_dir()))
        {
            return Err(CliError::refused_with(
                format!("Refusing to overwrite existing file: {}", path.display()),
                json!({"path":path}),
            ));
        }
    }
    Ok(())
}

/// `initCommand`.
pub fn init_command(
    parsed: &ParsedArgs,
    out: &mut Output,
    standalone: bool,
) -> Result<i32, CliError> {
    let opts = read_options(parsed)?;
    let crate_name = crate_name_from(&opts.app_name);
    let init_vars = InitVariables {
        app_name: opts.app_name.clone(),
        crate_name: crate_name.clone(),
        schema_id: opts.app_name.clone(),
        port: opts.port,
        version: opts.version.clone(),
        crate_deps: opts.crate_deps.clone(),
        react: super::starter::selected(&opts.settings, "react"),
        android: super::starter::selected(&opts.settings, "android"),
    };
    let schema_record = validate_starter(&opts, &init_vars)?;
    let mut created: Vec<String> = Vec::new();

    check_destination(&opts)?;
    let dir = &opts.directory;
    let start = parsed.flag_bool_present("dev");
    if start && (dir.exists() || !dir.parent().is_some_and(Path::is_dir)) {
        return Err(CliError::refused(
            "Use a new directory under an existing parent for --dev",
        ));
    }
    if start || parsed.flag_bool_present("check") {
        let report = check_local_start(&opts)?;
        if parsed.flag_bool_present("check") {
            out.emit(&report);
            return Ok(EXIT_OK);
        }
        // Never auto-execute code in a pre-existing destination.
        fs::create_dir(dir).map_err(|_| {
            CliError::refused("Choose a new directory under an existing writable parent for --dev")
        })?;
    }
    // The Rust crate is the source of truth.
    write_rust_scaffold(dir, &init_vars, &mut created)?;

    // The TypeScript surface is an optional, non-authoritative convenience.
    if opts.typescript {
        let ts_vars = TemplateVariables {
            react: super::starter::selected(&opts.settings, "react"),
            app_name: opts.app_name.clone(),
            port: opts.port,
            version: opts.version.clone(),
        };
        write_typescript_surface(dir, &ts_vars, &mut created)?;
    }

    for (file, body) in &opts.extra_files {
        write_file_fresh(&dir.join(file), body, &mut created)?;
    }
    if start {
        return launch_starter(&opts, standalone, out);
    }
    let mcp_config: Option<Value> = if opts.mcp {
        Some(create_mcp_client_config(&McpClientOptions {
            endpoint: format!("http://127.0.0.1:{}", opts.port),
            ..McpClientOptions::default()
        }))
    } else {
        None
    };

    let install_record = json!({ "skipped": true });
    let deps_kind = match &opts.crate_deps {
        CrateDeps::Git => "git",
        CrateDeps::Path(_) => "path",
        CrateDeps::Version(_) => "version",
    };

    let mut record = serde_json::Map::new();
    record.insert("ok".to_string(), json!(true));
    record.insert(
        "directory".to_string(),
        json!(opts.directory.to_string_lossy()),
    );
    record.insert("appName".to_string(), json!(opts.app_name));
    record.insert("crateName".to_string(), json!(crate_name));
    record.insert("port".to_string(), json!(opts.port));
    record.insert("version".to_string(), json!(opts.version));
    record.insert(
        "frameworkVersion".to_string(),
        json!(env!("CARGO_PKG_VERSION")),
    );
    record.insert("crateDeps".to_string(), json!(deps_kind));
    record.insert("starter".into(), opts.settings);
    record.insert("typescript".to_string(), json!(opts.typescript));
    record.insert("created".to_string(), json!(created));
    if let Some(mcp) = mcp_config {
        record.insert("mcp".to_string(), mcp);
    }
    record.insert("install".to_string(), install_record);
    record.insert("schemaCheck".to_string(), schema_record);
    out.emit(&Value::Object(record));

    Ok(EXIT_OK)
}

fn launch_starter(opts: &InitOptions, standalone: bool, out: &mut Output) -> Result<i32, CliError> {
    if opts.typescript {
        let installed = std::process::Command::new("pnpm")
            .args([
                "install",
                "--ignore-workspace",
                "--ignore-scripts",
                "--prefer-offline",
            ])
            .current_dir(&opts.directory)
            .stdout(std::process::Stdio::null())
            .status();
        if !installed.is_ok_and(|status| status.success()) {
            return Err(CliError::failure_with(
                "init.install",
                "Starter created. Check registry access, then run pnpm install and frick dev inside it.",
                json!({"directory":opts.directory,"filesWritten":true}),
            ));
        }
    }
    super::dev::supervise(
        &opts.directory,
        opts.settings["storage"].as_str().unwrap_or("sqlite"),
        super::starter::selected(&opts.settings, "react"),
        false,
        standalone,
        out,
    )
}
