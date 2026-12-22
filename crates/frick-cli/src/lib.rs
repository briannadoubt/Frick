//! The `frick` operational CLI (FR-252), ported from `apps/cli`.
//!
//! Output is JSON Lines by default — every command emits exactly one JSON
//! record on stdout. `--pretty` / `--json=pretty` switches to indented JSON.
//! Errors go to stderr as `{ "error": { code, message, details? } }`. Exit
//! codes: 0 ok, 1 failure, 2 usage, 3 framework refused.
//!
//! [`run`] is importable so tests can drive it without spawning a process; it
//! returns the exit code and the binary's `main` maps it to `process::exit`.

pub mod argv;
mod capabilities;
pub mod commands;
pub mod context;
pub mod errors;
pub mod init_templates;
pub mod mcp_config;
mod options;
pub mod output;
pub mod paths;
mod recovery;
mod starter_schema;
pub mod templates;

use serde_json::{Value, json};

use argv::parse_args;
use errors::{CliError, EXIT_OK, EXIT_USAGE};
use output::{Output, resolve_output_mode};

/// One command's help entry.
struct CommandSpec {
    name: &'static str,
    summary: &'static str,
    subcommands: &'static [&'static str],
}

const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "capabilities",
        summary: "List installed CLI contracts, support levels and possible side effects",
        subcommands: &[],
    },
    CommandSpec {
        name: "explain",
        summary: "Explain an SDK workflow and how to verify it",
        subcommands: commands::examples::TOPICS,
    },
    CommandSpec {
        name: "examples",
        summary: "Read SDK examples bundled with this CLI",
        subcommands: commands::examples::TOPICS,
    },
    CommandSpec {
        name: "agents",
        summary: "Refresh the generated section of AGENTS.md",
        subcommands: &["refresh"],
    },
    CommandSpec {
        name: "context",
        summary: "Describe a local app without executing project code",
        subcommands: &[],
    },
    CommandSpec {
        name: "recipe",
        summary: "Compose editable features in trusted starters",
        subcommands: &["list", "plan", "apply"],
    },
    CommandSpec {
        name: "change",
        summary: "Plan and apply typed changes in a trusted Rust starter",
        subcommands: &["plan", "apply"],
    },
    CommandSpec {
        name: "schema",
        summary: "Validate, regenerate, or export the schema",
        subcommands: &["check", "generate", "export"],
    },
    CommandSpec {
        name: "lint",
        summary: "Lint the current schema or compare it to a previous snapshot",
        subcommands: &[],
    },
    CommandSpec {
        name: "migrate",
        summary: "Manage framework migrations",
        subcommands: &["status", "up", "preview", "apply"],
    },
    CommandSpec {
        name: "doctor",
        summary: "Composite health check (schema, db, migrations, config)",
        subcommands: &[],
    },
    CommandSpec {
        name: "inspect",
        summary: "Inspect runtime state from the local DB",
        subcommands: &[
            "app",
            "server",
            "db",
            "jobs",
            "diagnostics",
            "incident",
            "local",
        ],
    },
    CommandSpec {
        name: "reset",
        summary: "Drop framework tables (development only, requires --dev)",
        subcommands: &[],
    },
    CommandSpec {
        name: "tenants",
        summary: "Manage the tenants ledger",
        subcommands: &["list", "create", "set-push"],
    },
    CommandSpec {
        name: "verify",
        summary: "Verify app builds, generated files or framework fixtures",
        subcommands: &[
            "app",
            "sync",
            "access",
            "offline",
            "recovery",
            "readiness",
            "generated",
            "framework",
        ],
    },
    CommandSpec {
        name: "backup",
        summary: "Stream a framework database dump as NDJSON",
        subcommands: &[],
    },
    CommandSpec {
        name: "restore",
        summary: "Restore a framework database from NDJSON (requires --confirm yes)",
        subcommands: &[],
    },
    CommandSpec {
        name: "dev",
        summary: "Run a starter locally, preview with --dry-run or exercise with --check",
        subcommands: &[],
    },
    CommandSpec {
        name: "deploy",
        summary: "Plan a deployment or preview an image build",
        subcommands: &["image", "plan", "apply", "snapshot", "verify"],
    },
    CommandSpec {
        name: "init",
        summary: "Scaffold an app, optionally install and launch it with --dev",
        subcommands: &[],
    },
    CommandSpec {
        name: "scaffold",
        summary: "Add an object, stream, or projection stub to a scaffolded app",
        subcommands: &["object", "stream", "projection"],
    },
    CommandSpec {
        name: "dashboard",
        summary: "Serve Fricken Dashboard for a running Frick server",
        subcommands: &[],
    },
    CommandSpec {
        name: "mcp",
        summary: "Run a stdio MCP server for agent access to documented Frick runtime surfaces",
        subcommands: &[],
    },
];

fn help_record() -> Value {
    let commands: Vec<Value> = COMMANDS
        .iter()
        .map(|c| {
            let mut map = serde_json::Map::new();
            map.insert("name".to_string(), json!(c.name));
            map.insert("summary".to_string(), json!(c.summary));
            if !c.subcommands.is_empty() {
                map.insert("subcommands".to_string(), json!(c.subcommands));
            }
            Value::Object(map)
        })
        .collect();
    json!({ "commands": commands })
}

/// Run the CLI against `argv` (the args *after* the program name), writing
/// records to `stdout` and errors to `stderr`. Returns the process exit code.
pub async fn run(
    argv: &[String],
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> i32 {
    dispatch(argv, stdout, stderr, false).await
}

/// Binary entry point. Allows the foreground development supervisor to own signals.
pub async fn run_binary(
    argv: &[String],
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> i32 {
    dispatch(argv, stdout, stderr, true).await
}

async fn dispatch(
    argv: &[String],
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    standalone: bool,
) -> i32 {
    if matches!(argv, [flag] if flag == "--version" || flag == "-V") {
        return match writeln!(stdout, "frick {}", env!("CARGO_PKG_VERSION")) {
            Ok(()) => EXIT_OK,
            Err(_) => 1,
        };
    }
    let parsed = parse_args(argv);
    let mut out = Output {
        mode: resolve_output_mode(&parsed),
        stdout,
        stderr,
    };

    let command = parsed.positional(0).unwrap_or("help").to_owned();
    if let Err(error) = options::validate(&parsed, argv, &command) {
        out.emit_command_error(&error, &command, parsed.positional(1));
        return error.exit_code;
    }
    if command == "help" || parsed.flag_bool_present("help") {
        out.emit(&help_record());
        return EXIT_OK;
    }
    let mut child = parsed;
    child.positionals.remove(0);

    let result: Result<i32, CliError> = match command.as_str() {
        "capabilities" => {
            out.emit(&capabilities::record());
            Ok(EXIT_OK)
        }
        "recipe" => commands::recipes::run(&child, &mut out),
        "change" => commands::changes::run(&child, &mut out),
        "explain" => commands::examples::show(&child, &mut out, true),
        "examples" => commands::examples::show(&child, &mut out, false),
        "agents" => match child.positional(0) {
            Some("refresh") => commands::agents::refresh(&mut out),
            _ => Err(CliError::usage("Expected frick agents refresh")),
        },
        "context" => commands::project::context(&mut out),
        "schema" => commands::schema::schema_command(&child, &mut out),
        "lint" => commands::lint::lint_command(&child, &mut out),
        "migrate" => commands::migrate::migrate_command(&child, &mut out).await,
        "doctor" => commands::doctor::doctor_command(&child, &mut out).await,
        "inspect" => commands::inspect::inspect_command(&child, &mut out).await,
        "reset" => commands::reset::reset_command(&child, &mut out).await,
        "tenants" => commands::tenants::tenants_command(&child, &mut out).await,
        "dev" => commands::dev::dev_command(&child, &mut out, standalone),
        "deploy" => commands::deploy::deploy_command(&child, &mut out),
        "init" => commands::init::init_command(&child, &mut out, standalone),
        "scaffold" => commands::scaffold::scaffold_command(&child, &mut out),
        "dashboard" => commands::dashboard::dashboard_command(&child, &mut out).await,
        "mcp" => commands::mcp::mcp_command(&child, &mut out).await,
        "verify" => commands::verify::verify_command(&child, &mut out),
        "backup" => commands::backup::backup_command(&child, &mut out).await,
        "restore" => commands::restore::restore_command(&child, &mut out).await,
        other => Err(unknown_command(other)),
    };

    match result {
        Ok(code) => code,
        Err(error) => {
            out.emit_command_error(&error, &command, child.positional(0));
            error.exit_code
        }
    }
}

/// Unknown command (`cli.unknown_command`, exit 2): the message + `available`
/// list match the TS `index.ts:104-114`.
fn unknown_command(command: &str) -> CliError {
    CliError {
        code: "cli.unknown_command".to_string(),
        message: format!("Unknown command: {command}"),
        details: Some(json!({
            "available": COMMANDS.iter().map(|c| c.name).collect::<Vec<_>>()
        })),
        exit_code: EXIT_USAGE,
    }
}

/// Map an unknown-command result to the usage exit code, for callers that want
/// the constant without inspecting the error.
#[must_use]
pub const fn usage_exit_code() -> i32 {
    EXIT_USAGE
}
