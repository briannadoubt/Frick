//! Shared context: turn `--db-path`/`--env` flags into a loaded
//! [`FrickConfig`] and (optionally) an opened [`FrickStore`].
//!
//! Ported from `apps/cli/src/context.ts`. The Rust `load_frick_config` reads an
//! [`EnvSource`] rather than an overrides bag, so the CLI flags are layered as
//! `FRICK_DB_PATH` / `FRICK_ENV` over the real process environment — preserving
//! the TS precedence CLI flags > env vars > defaults. Invalid environments fail before store access.

use frick_server::config::{EnvSource, ProcessEnv};
use frick_server::{FrickConfig, load_frick_config};
use frick_store::{FrickStore, FrickStoreOptions};

use crate::argv::ParsedArgs;
use crate::errors::CliError;

/// The resolved `--db-path` / `--env` overrides.
#[derive(Debug, Clone, Default)]
pub struct ContextFlags {
    /// `--db-path` override (`FRICK_DB_PATH`).
    pub db_path: Option<String>,
    /// `--env` override (`FRICK_ENV`).
    pub env: Option<String>,
}

/// Extract the shared context flags.
#[must_use]
pub fn context_flags_from(parsed: &ParsedArgs) -> ContextFlags {
    let db_path = parsed.flag_str("db-path").map(ToString::to_string);
    let env = parsed.flag_str("env").map(ToString::to_string);
    ContextFlags { db_path, env }
}

/// An [`EnvSource`] that layers a small set of CLI-derived overrides on top of
/// the real process environment, so `load_frick_config` honours CLI > env >
/// defaults.
struct OverlayEnv {
    base: ProcessEnv,
    db_path: Option<String>,
    env: Option<String>,
}

impl EnvSource for OverlayEnv {
    fn get(&self, key: &str) -> Option<String> {
        match key {
            "FRICK_DB_PATH" if self.db_path.is_some() => self.db_path.clone(),
            "FRICK_ENV" if self.env.is_some() => self.env.clone(),
            _ => self.base.get(key),
        }
    }
}

/// Load config with the same precedence as the server (`loadConfig` in TS).
/// A config parse error surfaces as a `cli.config` failure (exit 1) — the TS
/// `loadFrickConfig` throw is caught by the top-level handler the same way.
pub fn load_config(ctx: &ContextFlags) -> Result<FrickConfig, CliError> {
    let environment = ctx
        .env
        .clone()
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("FRICK_ENV"));
    if environment
        .is_some_and(|e| !matches!(e.to_str(), Some("development" | "test" | "production")))
    {
        return Err(CliError::usage(
            "--env or FRICK_ENV must be development, test or production",
        ));
    }
    let overlay = OverlayEnv {
        base: ProcessEnv,
        db_path: ctx.db_path.clone(),
        env: ctx.env.clone(),
    };
    load_frick_config(&overlay).map_err(|err| CliError::failure("cli.config", err.0))
}

/// Open a store against the configured DB. The store opens with `seed: false`
/// and `idempotency_key_prune_interval_ms: 0` — the CLI must never mutate a DB
/// it was asked to read (`openStore` in TS).
pub async fn open_store(config: &FrickConfig) -> Result<FrickStore, CliError> {
    let options = FrickStoreOptions {
        path: config.db_path.clone(),
        seed: false,
        idempotency_key_prune_interval_ms: Some(0),
        ..FrickStoreOptions::default()
    };
    FrickStore::open(options)
        .await
        .map_err(|err| CliError::failure("cli.store", err.to_string()))
}

pub(crate) fn database_config(parsed: &ParsedArgs) -> Result<FrickConfig, CliError> {
    let flags = context_flags_from(parsed);
    let config = load_config(&flags)?;
    match config.db_driver {
        frick_server::config::DbDriver::Postgres if flags.db_path.is_some() => Err(
            CliError::refused("Do not combine --db-path with PostgreSQL"),
        ),
        frick_server::config::DbDriver::Sqlite if config.database_url.is_some() => {
            Err(CliError::refused(
                "Unset FRICK_DATABASE_URL for SQLite or select FRICK_DB_DRIVER=postgres",
            ))
        }
        _ => Ok(config),
    }
}

pub(crate) fn target_path(config: &FrickConfig) -> &str {
    match config.db_driver {
        frick_server::config::DbDriver::Postgres => "postgres",
        frick_server::config::DbDriver::Sqlite => &config.db_path,
    }
}

pub(crate) async fn open_database(config: &FrickConfig) -> Result<FrickStore, CliError> {
    FrickStore::open(FrickStoreOptions {
        path: config.db_path.clone(),
        db_driver: match config.db_driver {
            frick_server::config::DbDriver::Postgres => frick_store::StoreDriverKind::Postgres,
            frick_server::config::DbDriver::Sqlite => frick_store::StoreDriverKind::Sqlite,
        },
        database_url: config.database_url.clone(),
        schema: Some(crate::commands::schema::active_schema()?),
        seed: false,
        idempotency_key_prune_interval_ms: Some(0),
        ..Default::default()
    })
    .await
    .map_err(|_| {
        CliError::failure(
            "cli.store",
            "Cannot open the selected database with the active schema",
        )
    })
}
