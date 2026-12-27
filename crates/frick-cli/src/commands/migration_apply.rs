//! Promote trusted, reviewed app exports. Never transform live records here.
use super::migration_preview::{load, report};
use crate::{
    argv::ParsedArgs,
    commands::{change_files, changes, project, readiness, schema::APP_OUTPUTS},
    errors::{CliError, EXIT_OK},
    output::Output,
};
use frick_protocol::FrickSchema;
use serde_json::json;
use std::{fs, path::Path};

fn exported(root: &Path) -> Result<FrickSchema, CliError> {
    load(
        root.join("schema.json")
            .to_str()
            .ok_or_else(|| CliError::usage("Expected UTF-8 app path"))?,
        "schema.json",
    )
}

fn io(_: std::io::Error) -> CliError {
    CliError::failure(
        "migrate.stage",
        "Cannot stage generator. Check Cargo.lock, starter metadata and file permissions.",
    )
}

fn generate(root: &Path, expected: &FrickSchema) -> Result<tempfile::TempDir, CliError> {
    let temp = tempfile::tempdir().map_err(io)?;
    let dir = temp.path();
    fs::create_dir(dir.join(".frick")).map_err(io)?;
    for name in ["Cargo.toml", "Cargo.lock", ".frick/starter.json"] {
        fs::copy(root.join(name), dir.join(name)).map_err(io)?;
    }
    changes::stage_files(root, dir, "src")?;
    changes::cargo(dir, &["run", "--quiet"])?;
    if &exported(dir)? != expected {
        return Err(CliError::refused(
            "Staged Rust source did not produce the reviewed candidate. Preview again.",
        ));
    }
    for file in APP_OUTPUTS {
        if !dir
            .join(file)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
            || dir.join(file).canonicalize().map_err(io)?
                != dir.canonicalize().map_err(io)?.join(file)
        {
            return Err(CliError::refused("Missing or unsafe generated output"));
        }
    }
    Ok(temp)
}

pub(super) fn apply(parsed: &ParsedArgs, out: &mut Output<'_>) -> Result<i32, CliError> {
    let candidate_path = parsed
        .flag_str("candidate")
        .ok_or_else(|| CliError::usage("Expected --candidate <export.json>"))?;
    let confirm = parsed
        .flag_str("confirm")
        .ok_or_else(|| CliError::usage("Expected --confirm <planDigest> from migrate preview"))?;
    let root = project::root()
        .ok_or_else(|| CliError::refused("Run migrate apply in a trusted Frick starter."))?;
    let base = readiness::fingerprint(&root)
        .ok_or_else(|| CliError::refused("Cannot fingerprint app. Check linked files."))?;
    let current = exported(&root)?;
    let candidate = load(candidate_path, "candidate")?;
    let plan = report(&current, &candidate);
    if plan["planDigest"] != confirm {
        return Err(CliError::refused(
            "Stale migration plan. Preview again against the app's current schema.json.",
        ));
    }
    if plan["potentialDataLoss"] == true && !parsed.flag_bool_present("allow-data-loss") {
        return Err(CliError::refused(
            "Potential data loss requires --allow-data-loss and a reviewed transformation. This command only supports additive migrations.",
        ));
    }
    if plan["risk"] != "additive"
        || candidate.schema_revision <= current.schema_revision
        || candidate.hash.is_empty()
    {
        return Err(CliError::refused(
            "Only additive changes with a new hash and increasing revision can be applied. Backfills and destructive transformations require a separate migration.",
        ));
    }
    let staged = generate(&root, &candidate)?;
    if load(candidate_path, "candidate")? != candidate {
        return Err(CliError::refused(
            "Candidate changed during generation. Preview again.",
        ));
    }
    let files = APP_OUTPUTS.map(str::to_owned);
    change_files::commit(&root, staged.path(), &files, &base, None)?;
    out.emit(
        &json!({"ok":true,"command":"migrate apply","planDigest":confirm,
        "schemaRevision":candidate.schema_revision,"written":files,"storeModified":false}),
    );
    Ok(EXIT_OK)
}
