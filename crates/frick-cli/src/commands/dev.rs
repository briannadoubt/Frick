//! Local starter supervision and non-executing profile previews.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use serde_json::{Value, json};
use std::process::Command;

/// Run a development profile in a generated app. Library callers retain their process.
pub fn dev_command(
    parsed: &ParsedArgs,
    out: &mut Output,
    standalone: bool,
) -> Result<i32, CliError> {
    let root = super::project::root();
    let config = root
        .as_ref()
        .map(|root| root.join(".frick/starter.json"))
        .filter(|path| path.is_file());
    let settings: Value = if let Some(path) = &config {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(|| CliError::usage("Invalid .frick/starter.json"))?
    } else {
        Value::Null
    };
    let profile = parsed
        .flag_str("profile")
        .or_else(|| settings["storage"].as_str())
        .unwrap_or("sqlite");
    if !matches!(profile, "sqlite" | "postgres" | "redpanda") {
        return Err(CliError::usage(
            "--profile must be sqlite, postgres or redpanda",
        ));
    }
    let web = settings["clients"]
        .as_array()
        .is_some_and(|items| items.iter().any(|v| v == "react"));
    let check = parsed.flag_bool_present("check");
    if parsed.flag_bool_present("dry-run") {
        if check {
            return Err(CliError::usage("Choose --dry-run or --check"));
        }
        let mut plan = json!({"ok":true,"command":"dev","dryRun":true,"profile":profile,"started":false,
            "storage":if profile=="redpanda"{"sqlite"}else{profile},
            "env":{"FRICK_PLATFORM_EVENTS_DRIVER":"sqlite"},
            "steps":if config.is_some(){vec!["generate schema","start local services","check readiness","seed accounts"]}else{vec!["cargo run -p frick-server"]},
            "web":web,"starterAvailable":config.is_some()});
        if profile == "redpanda" {
            plan["broker"] = json!({"probe":"produce and consume","platformEventsConnected":false});
        }
        out.emit(&plan);
        return Ok(EXIT_OK);
    }
    let Some(root) = root.filter(|_| config.is_some()) else {
        return Err(CliError::failure_with(
            "cli.unsupported",
            "Start frick dev in a trusted starter containing .frick/starter.json.",
            json!({"executed":false,"previewFlag":"--dry-run"}),
        ));
    };
    supervise(&root, profile, web, check, standalone, out)
}

pub(super) fn supervise(
    root: &std::path::Path,
    profile: &str,
    web: bool,
    check: bool,
    standalone: bool,
    out: &mut Output,
) -> Result<i32, CliError> {
    let mut command = Command::new("python3");
    command.current_dir(root).args([
        "-I",
        "-c",
        include_str!("../starter/local.py"),
        "--profile",
        profile,
    ]);
    if web {
        command.arg("--web");
    }
    if check {
        command.arg("--check");
    }
    let io = |_: std::io::Error| {
        CliError::failure("dev.runtime", "Install Python 3 to start local services")
    };
    // The supervisor must receive SIGTERM directly so it can reap its server and containers.
    #[cfg(unix)]
    if standalone {
        use std::os::unix::process::CommandExt;
        return Err(io(command.exec()));
    }
    #[cfg(not(unix))]
    let _ = standalone;
    if !check {
        let status = command.status().map_err(io)?;
        return Ok(status.code().unwrap_or(1));
    }
    let output = command.output().map_err(io)?;
    if !output.status.success() {
        return Err(CliError::failure(
            "dev.failed",
            "Local services failed. Check the app settings and .frick/local/server.log.",
        ));
    }
    let record: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| CliError::failure("dev.invalid", "Missing startup record"))?;
    out.emit(&record);
    Ok(EXIT_OK)
}
