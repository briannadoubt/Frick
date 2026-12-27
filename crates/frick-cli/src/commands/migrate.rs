//! `frick migrate status|up|preview|apply` (ported from `apps/cli/src/commands/migrate.ts`).
//!
//! DEVIATION: the TS opens a raw `node:sqlite` handle; the Rust CLI opens the
//! same SQLite database through [`frick_store::SqlDriver`] and drives the
//! framework migration runner directly. `SqlDriver::open_sqlite` creates parent
//! directories unless the path is `:memory:` — matching the TS `mkdirSync`.

use crate::context::{database_config, target_path};
use frick_store::migrations::{
    FRAMEWORK_MIGRATIONS, MigrationRunnerOptions, list_applied_migrations, run_framework_migrations,
};
use frick_store::migrations::{
    FRAMEWORK_MIGRATIONS_PG, list_applied_migrations_postgres, run_framework_migrations_postgres,
};
use frick_store::{SqlDialect, SqlDriver};
use serde_json::json;

use crate::argv::ParsedArgs;

use crate::errors::{CliError, EXIT_OK};
use crate::output::Output;

#[path = "migration_apply.rs"]
mod migration_apply;
#[path = "migration_preview.rs"]
pub(crate) mod migration_preview;

/// `migrateCommand`.
pub async fn migrate_command(parsed: &ParsedArgs, out: &mut Output<'_>) -> Result<i32, CliError> {
    match parsed.positional(0) {
        Some("apply") => migration_apply::apply(parsed, out),
        Some("preview") => migration_preview::preview(parsed, out),
        Some("status") => migrate_status(parsed, out).await,
        Some("up") => migrate_up(parsed, out).await,
        other => Err(CliError::usage_with(
            format!(
                "Unknown migrate subcommand: {}",
                other.unwrap_or("<missing>")
            ),
            json!({ "expected": ["status", "up", "preview", "apply"] }),
        )),
    }
}

fn open_driver(config: &frick_server::FrickConfig) -> Result<SqlDriver, CliError> {
    if config.db_driver == frick_server::config::DbDriver::Postgres {
        return SqlDriver::open_postgres(
            config
                .database_url
                .as_deref()
                .ok_or_else(|| CliError::refused("Missing Postgres URL"))?,
        )
        .map_err(|_| CliError::failure("cli.store", "Cannot open Postgres"));
    }
    SqlDriver::open_sqlite(&config.db_path)
        .map_err(|err| CliError::failure("cli.store", err.to_string()))
}

async fn migrate_status(parsed: &ParsedArgs, out: &mut Output<'_>) -> Result<i32, CliError> {
    let config = database_config(parsed)?;
    let driver = open_driver(&config)?;
    let (applied, migrations) = match driver.dialect() {
        SqlDialect::Postgres => (
            list_applied_migrations_postgres(&driver).await,
            &FRAMEWORK_MIGRATIONS_PG,
        ),
        SqlDialect::Sqlite => (
            list_applied_migrations(&driver).await,
            &FRAMEWORK_MIGRATIONS,
        ),
    };
    let applied = applied.map_err(|err| CliError::failure("cli.store", err.to_string()))?;
    let applied_ids: std::collections::HashSet<&str> =
        applied.iter().map(|row| row.id.as_str()).collect();
    let pending: Vec<_> = migrations
        .iter()
        .filter(|m| !applied_ids.contains(m.id.as_str()))
        .map(|m| {
            json!({
                "id": m.id,
                "schemaRevision": m.schema_revision,
                "description": m.description,
            })
        })
        .collect();
    let applied_json: Vec<_> = applied
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "schemaRevision": row.schema_revision,
                "appliedAt": row.applied_at,
                "checksum": row.checksum,
                "durationMs": row.duration_ms,
            })
        })
        .collect();
    out.emit(&json!({
        "dbPath": target_path(&config),
        "env": config.env.as_str(),
        "applied": applied_json,
        "pending": pending,
    }));
    driver.close().await;
    Ok(EXIT_OK)
}

async fn migrate_up(parsed: &ParsedArgs, out: &mut Output<'_>) -> Result<i32, CliError> {
    let config = database_config(parsed)?;
    if config.env.is_production() && !parsed.flag_bool_present("confirm-prod") {
        return Err(CliError::refused_with(
            "Refusing to run migrations against a production-mode config without --confirm-prod",
            json!({ "env": config.env.as_str(), "dbPath": target_path(&config) }),
        ));
    }
    let driver = open_driver(&config)?;
    let revision = super::schema::active_schema()?.schema_revision;
    let options = MigrationRunnerOptions::default();
    let result = match driver.dialect() {
        SqlDialect::Postgres => run_framework_migrations_postgres(&driver, revision, options).await,
        SqlDialect::Sqlite => run_framework_migrations(&driver, revision, options).await,
    }
    .map_err(|err| CliError::failure("cli.migrate", err.to_string()))?;
    let applied: Vec<_> = result
        .applied
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "schemaRevision": row.schema_revision,
                "appliedAt": row.applied_at,
                "durationMs": row.duration_ms,
            })
        })
        .collect();
    let already_applied: Vec<_> = result
        .already_applied
        .iter()
        .map(|row| row.id.clone())
        .collect();
    out.emit(&json!({
        "dbPath": target_path(&config),
        "env": config.env.as_str(),
        "applied": applied,
        "alreadyApplied": already_applied,
    }));
    driver.close().await;
    Ok(EXIT_OK)
}
