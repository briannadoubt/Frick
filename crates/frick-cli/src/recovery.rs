//! Only static suggestions belong here. Never replay argv, credentials or
//! production confirmation flags into a command an agent may run.
use serde_json::{Value, json};

pub(crate) fn guidance(command: &str, action: Option<&str>, code: &str) -> Value {
    let (resource, instruction, next, verify) = recommendation(command, action, code);
    json!({
        "resource": resource,
        "instruction": instruction,
        "command": next,
        "destructive": matches!(command,"reset"|"restore") || (command=="deploy" && matches!(action,Some("apply"|"snapshot"))) || (command == "migrate" && action == Some("up")),
        "verify": verify,
    })
}

type Recommendation = (
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
);

fn recommendation(command: &str, action: Option<&str>, code: &str) -> Recommendation {
    match (command, action, code) {
        ("init", _, "init.prerequisites") => (
            "local starter",
            "Apply the listed fixes and repeat the same init request with --check.",
            None,
            "frick doctor",
        ),
        (_, _, "cli.config") => (
            "configuration",
            "Check the environment and required configuration locally.",
            None,
            "frick doctor",
        ),
        (_, _, "verify.generatedDrift") => (
            "generated bindings",
            "Review local edits before regenerating from the trusted app root.",
            Some("frick schema generate"),
            "frick verify generated",
        ),
        (_, _, "schema.generate" | "verify.generator") => (
            "schema build",
            "Check the Rust toolchain and dependencies in the app root.",
            Some("cargo check"),
            "frick verify generated",
        ),
        (_, _, "schema.invalid") => (
            "schema",
            "Check the active schema path. Generate a missing app export from its root.",
            None,
            "frick schema check",
        ),
        (
            _,
            _,
            "cli.io"
            | "verify.io"
            | "schema.generate.mkdir"
            | "schema.generate.write"
            | "schema.export.write",
        ) => (
            "filesystem",
            "Check file ownership, permissions and available space before retrying.",
            None,
            "frick help",
        ),
        ("deploy" | "dev", _, "cli.unsupported") => preview(command, action),
        ("deploy", Some("apply" | "snapshot"), _) => (
            "deployment",
            "Inspect current containers, volumes and backup destination before retrying.",
            None,
            "frick deploy plan --help",
        ),
        ("migrate", _, _) => (
            "migrations",
            "Inspect the target and pending changes. Obtain authorization before applying.",
            None,
            "frick migrate status",
        ),
        ("restore" | "reset", _, _) => (
            "database",
            "Stop and confirm the target, authorization and recovery plan.",
            None,
            "frick doctor",
        ),
        ("tenants", Some("set-push"), _) => (
            "push credentials",
            "Check credential file access and tenant authorization locally.",
            None,
            "frick tenants list",
        ),
        ("mcp", _, _) => (
            "MCP configuration",
            "Check endpoint, session access and allowed operations without enabling writes.",
            None,
            "frick mcp --print-config",
        ),
        (_, _, "cli.store" | "cli.backup" | "doctor.failed") => (
            "storage",
            "Inspect database connectivity and permissions for the original target.",
            None,
            "frick doctor",
        ),
        ("verify", _, "verify.drift" | "verify.fixtureMissing") => (
            "framework fixtures",
            "Review codegen changes and fixture paths.",
            None,
            "frick verify framework",
        ),
        _ => (
            "command",
            "Check the supported options and correct the request.",
            Some("frick help"),
            "frick help",
        ),
    }
}

fn preview(command: &str, action: Option<&str>) -> Recommendation {
    let (resource, next) = match (command, action) {
        ("deploy", Some("image")) => ("image", "frick deploy image --dry-run"),
        ("deploy", _) => ("deployment", "frick deploy --dry-run"),
        _ => ("development services", "frick dev --dry-run"),
    };
    (
        resource,
        "Preview only. No actions were executed.",
        Some(next),
        next,
    )
}
