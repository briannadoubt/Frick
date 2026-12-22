//! Command handlers for the `frick` CLI. Each returns `Result<i32, CliError>`
//! where the `i32` is the success-path exit code; the top-level `run()` maps
//! both arms onto a process exit code.

pub(crate) mod agents;
mod app_checks;
pub mod backup;
mod change_files;
pub(crate) mod changes;
pub mod dashboard;
pub mod deploy;
pub mod dev;
pub mod doctor;
pub(crate) mod examples;
mod incident;
pub mod init;
pub mod inspect;
pub mod lint;
pub mod mcp;
pub mod migrate;
pub(crate) mod project;
mod project_mcp;
mod readiness;
pub(crate) mod recipes;
mod release_plan;
pub mod reset;
pub mod restore;
pub mod scaffold;
pub mod schema;
mod starter;
pub mod tenants;
pub mod verify;

/// Plan-only commands must never acknowledge execution.
fn require_preview(
    parsed: &crate::argv::ParsedArgs,
    command: &str,
) -> Result<(), crate::errors::CliError> {
    if parsed.flag_bool_present("dry-run") {
        return Ok(());
    }
    Err(crate::errors::CliError::failure_with(
        "cli.unsupported",
        format!(
            "Execution is unavailable for `frick {command}`. Add --dry-run to preview the plan."
        ),
        serde_json::json!({"command": command, "executed": false, "previewFlag": "--dry-run"}),
    ))
}
