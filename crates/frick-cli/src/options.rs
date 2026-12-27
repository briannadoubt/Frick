//! Shared command-line option declarations and pre-dispatch validation.
use crate::{
    argv::{FlagValue, ParsedArgs},
    errors::CliError,
};

pub(crate) const GLOBAL: &str = "help pretty json";
pub(crate) fn options(command: &str, action: Option<&str>) -> (&'static str, usize) {
    match (command, action) {
        ("recipe", Some("list")) => ("", 1),
        ("recipe", Some("apply")) => ("names confirm", 1),
        ("recipe", _) => ("names", 1),
        ("change", Some("apply")) => ("input confirm", 1),
        ("change", _) => ("input", 1),
        ("schema", Some("export")) => ("out", 1),
        ("verify", Some("recovery")) => ("against", 1),
        ("verify", Some("readiness")) => ("evidence against initial", 1),
        ("verify", None | Some("app")) => ("all against", 1),
        ("context" | "capabilities", _) => ("", 0),
        ("inspect", Some("local")) => ("tenant-id user-id limit", 1),
        ("inspect", Some("incident")) => ("input tenant-id trace-id alert-file", 1),
        ("inspect", Some("app"))
        | ("explain" | "schema" | "verify" | "agents", _)
        | ("examples", None) => ("", 1),
        ("examples", Some(_)) => ("platform", 1),
        ("lint", _) => ("against", 0),
        ("doctor", _) => ("db-path env", 0),
        ("migrate", Some("apply")) => ("candidate confirm allow-data-loss", 1),
        ("migrate", Some("preview")) => ("against candidate", 1),
        ("migrate", Some("up")) => ("db-path env confirm-prod", 1),
        ("inspect", Some("diagnostics")) => ("db-path env tenant-id", usize::MAX),
        ("migrate" | "inspect", _) => ("db-path env", 1),
        ("reset", _) => ("db-path env dev", 0),
        ("tenants", Some("list")) => ("db-path env include-archived", 1),
        ("tenants", Some("create")) => ("db-path env display-name", 2),
        ("tenants", Some("set-push")) => (
            "db-path env platform sandbox p8 key-id team-id bundle-id service-account subject public-key private-key",
            2,
        ),
        ("backup", _) => ("db-path env output tenant-id", 0),
        ("restore", _) => ("db-path env confirm input overwrite force-schema-drift", 0),
        ("dev", _) => ("profile dry-run check", 0),
        ("deploy", Some("plan")) => ("image target environment host backup-dir port", 1),
        ("deploy", Some("verify")) => ("plan snapshot confirm", 1),
        ("deploy", Some("snapshot")) => ("plan confirm", 1),
        ("deploy", Some("apply")) => ("plan confirm evidence initial", 1),
        ("deploy", None) => ("profile dry-run", 0),
        ("deploy", Some("image")) => ("dry-run tag dockerfile context push", 1),
        ("deploy", Some(_)) => ("dry-run", 1),
        ("init", _) => (
            "name port version check dev clients storage auth features install no-install skip-schema-check mcp no-typescript typescript agents crate-deps crates-dir",
            1,
        ),
        ("scaffold", _) => ("directory cwd", 2),
        ("dashboard", _) => ("host port endpoint", 0),
        ("mcp", _) => (
            "token tenant user endpoint allow-writes readonly print-config project allow-project-writes allow-dev allow-dev-backup allow-dev-restore audit-file local-plan allow-local-apply allow-local-snapshot",
            0,
        ),
        _ => ("", usize::MAX),
    }
}
pub(crate) fn boolean(name: &str) -> bool {
    matches!(
        name,
        "help"
            | "pretty"
            | "json"
            | "confirm-prod"
            | "dev"
            | "include-archived"
            | "sandbox"
            | "overwrite"
            | "force-schema-drift"
            | "initial"
            | "all"
            | "check"
            | "dry-run"
            | "push"
            | "install"
            | "no-install"
            | "skip-schema-check"
            | "mcp"
            | "no-typescript"
            | "typescript"
            | "allow-data-loss"
            | "allow-dev"
            | "allow-dev-backup"
            | "allow-dev-restore"
            | "allow-local-apply"
            | "allow-local-snapshot"
            | "project"
            | "allow-project-writes"
            | "allow-writes"
            | "readonly"
            | "print-config"
    )
}
pub(crate) fn validate(args: &ParsedArgs, raw: &[String], command: &str) -> Result<(), CliError> {
    let action = args.positional(1);
    let (names, max) = options(command, action);
    if raw.iter().filter(|t| t.starts_with("--")).count() != args.flags.len() {
        return Err(CliError::usage("Each option may be supplied only once"));
    }
    if args.positionals.len().saturating_sub(1) > max {
        let label = if command == "deploy" {
            "deploy image"
        } else {
            command
        };
        return Err(CliError::usage(format!(
            "{label} does not accept extra positional arguments"
        )));
    }
    for (key, value) in &args.flags {
        if !GLOBAL
            .split_whitespace()
            .chain(names.split_whitespace())
            .any(|k| k == key)
        {
            return Err(CliError::usage(format!(
                "Unknown option --{key} for {command}"
            )));
        }
        match value {
            FlagValue::Bool(_) if boolean(key) => (),
            FlagValue::Str(v) if !boolean(key) && !v.trim().is_empty() => (),
            FlagValue::Str(v) if key == "json" && v == "pretty" => (),
            FlagValue::Str(v)
                if (matches!(key.as_str(), "install" | "typescript")
                    || (key == "dry-run" && command == "deploy"))
                    && v == "false" => {}
            FlagValue::Str(v) if key == "mcp" && v == "true" => (),
            _ => {
                return Err(CliError::usage(format!(
                    "Invalid or missing value for --{key}"
                )));
            }
        }
    }
    for (a, b) in [
        ("no-install", "install"),
        ("typescript", "no-typescript"),
        ("cwd", "directory"),
        ("readonly", "allow-writes"),
    ] {
        if args.flag_present(a) && args.flag_present(b) {
            return Err(CliError::usage(format!("Cannot combine --{a} with --{b}")));
        }
    }
    Ok(())
}
