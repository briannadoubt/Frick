//! Read-only discovery. Never invoke the app, load dotenv, or query a running service.
use super::schema::{APP_OUTPUTS, is_app_root};
use crate::{
    errors::{CliError, EXIT_OK},
    output::Output,
};
use frick_protocol::{FrickSchema, schema::validate_schema};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(super) fn root() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    let nearest = cwd
        .ancestors()
        .find(|dir| dir.join("Cargo.toml").is_file() && dir.join("src/main.rs").is_file())?;
    is_app_root(nearest).then(|| nearest.to_path_buf())
}

fn read_json(path: &Path) -> Option<Value> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn snapshot(root: &Path) -> (&'static str, Value) {
    let path = root.join("schema.json");
    if !path.exists() {
        return ("missing", Value::Null);
    }
    let Some(schema) = read_json(&path)
        .and_then(|v| serde_json::from_value::<FrickSchema>(v).ok())
        .filter(|s| validate_schema(s).is_ok())
    else {
        return ("invalid", Value::Null);
    };
    let modified = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    let state = if modified(&root.join("src/main.rs"))
        .zip(modified(&path))
        .is_some_and(|(src, export)| src > export)
    {
        "sourceNewer"
    } else {
        "unverified"
    };
    // Serialize typed declarations only. Never echo extension fields or configuration.
    (
        state,
        json!({"id":schema.schema_id,"version":schema.schema_version,"revision":schema.schema_revision,
        "compatibility":{"policy":schema.compatibility,"minimumClientRevision":schema.minimum_client_revision,"minimumServerRevision":schema.minimum_server_revision,"deployed":"unknown"},
        "objects":schema.objects,"streams":schema.streams,"events":schema.events,"projections":schema.projections,
        "jobs":schema.jobs,"blobs":schema.blobs,"signals":schema.signals,"presences":schema.presences}),
    )
}

pub(crate) fn context(out: &mut Output) -> Result<i32, CliError> {
    let root = root().ok_or_else(|| {
        CliError::failure(
            "context.projectMissing",
            "Run frick context inside a Frick app created with frick init.",
        )
    })?;
    let (state, schema) = snapshot(&root);
    let config = read_json(&root.join("frick.config.json")).unwrap_or_default();
    let starter = read_json(&root.join(".frick/starter.json")).unwrap_or_default();
    let auth = match starter["auth"].as_str() {
        Some("demo") => "demo",
        Some("password") => "password",
        _ => "unknown",
    };
    let storage = match starter["storage"].as_str() {
        Some("sqlite") => "sqlite",
        Some("postgres") => "postgres",
        _ => "unknown",
    };
    let project = read_json(&root.join(".frick/project.json")).unwrap_or_default();
    let environments = read_json(&root.join(".frick/environments.json")).unwrap_or_default();
    let port = config["port"]
        .as_u64()
        .or_else(|| starter["port"].as_u64())
        .or_else(|| environments["development"]["port"].as_u64())
        .filter(|p| (1..=65535).contains(p));
    let environment = match std::env::var("FRICK_ENV")
        .ok()
        .as_deref()
        .or_else(|| config["env"].as_str())
    {
        Some("development") => "development",
        Some("production") => "production",
        Some("test") => "test",
        _ => "unknown",
    };
    let missing: Vec<_> = APP_OUTPUTS
        .iter()
        .filter(|f| !root.join(f).is_file())
        .collect();
    let next = if state == "unverified" && missing.is_empty() {
        "frick verify generated"
    } else {
        "frick schema generate"
    };
    out.emit(&json!({"ok":true,"formatVersion":1,"root":root,"purpose":project["purpose"].as_str().unwrap_or("unknown"),
        "editable":["src/main.rs","Cargo.toml","README.md"],"generated":APP_OUTPUTS,"missing":missing,
        "schema":schema,"exportState":state,"schemaPathOverridePresent":std::env::var_os("FRICK_SCHEMA_PATH").is_some(),
        "clients":{"typescriptPackage":root.join("package.json").is_file(),"swiftApp":root.join("ios/project.yml").is_file() || root.join("Package.swift").is_file(),"androidApp":root.join("android/settings.gradle.kts").is_file() || root.join("settings.gradle.kts").is_file()},
        "configuredStorage":storage,"access":{"authentication":auth,"policies":"unknown"},"services":[{"name":"server","configuredPort":port,"running":"unknown"}],
        "environment":environment,"migrations":"unknown","next":[{"command":next,"cwd":root,"executesProjectCode":true}]}));
    Ok(EXIT_OK)
}
