//! Developer-only, bounded inspection of a generated SQLite starter.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use frick_protocol::{
    FrickSchema,
    codec::{PackedRecord, unpack_object_record},
};
use frick_server::object_visibility::owner_field_for_type;
use frick_store::{DEFAULT_APP_ID, packed::decode_packed};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn unavailable() -> CliError {
    CliError::failure(
        "inspect.unavailable",
        "Expected a stable local SQLite starter with a matching schema export. Stop local writes and retry.",
    )
}

fn read_json(path: &Path, max: u64) -> Result<Value, CliError> {
    let meta = path.symlink_metadata().map_err(|_| unavailable())?;
    if !meta.is_file() || meta.len() > max {
        return Err(unavailable());
    }
    serde_json::from_slice(&fs::read(path).map_err(|_| unavailable())?).map_err(|_| unavailable())
}

// Opening even a read-only WAL database can create shared memory sidecars.
// Snapshot regular files in private scratch space. Reject concurrent changes.
fn snapshot(dir: &Path, scratch: &Path) -> Result<Connection, CliError> {
    let state = || -> Result<_, CliError> {
        let mut files = Vec::new();
        for name in ["app.sqlite", "app.sqlite-wal"] {
            let path = dir.join(name);
            match path.symlink_metadata() {
                Ok(m) if m.is_file() && m.len() <= 128 * 1024 * 1024 => {
                    files.push((name, m.len(), m.modified().map_err(|_| unavailable())?));
                }
                Err(e) if name.ends_with("-wal") && e.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err(unavailable()),
            }
        }
        if dir.join("app.sqlite-journal").exists() {
            return Err(unavailable());
        }
        Ok(files)
    };
    let before = state()?;
    for (name, _, _) in &before {
        fs::copy(dir.join(name), scratch.join(name)).map_err(|_| unavailable())?;
    }
    if before != state()? {
        return Err(unavailable());
    }
    let conn =
        Connection::open_with_flags(scratch.join("app.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| unavailable())?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")
        .map_err(|_| unavailable())?;
    Ok(conn)
}

fn records(
    conn: &Connection,
    schema: &FrickSchema,
    tenant: &str,
    user: &str,
    limit: usize,
) -> Result<Value, CliError> {
    let mut scan = conn
        .prepare(
            "SELECT object_type, object_id, version, packed FROM objects
         WHERE tenant_id=?1 AND app_id=?2 AND length(packed)<=1048576
         AND length(object_id)<=512 ORDER BY object_type, object_id LIMIT 501",
        )
        .map_err(|_| unavailable())?;
    let mut grants = conn
        .prepare(
            "SELECT MAX(CASE permission WHEN 'write' THEN 2 WHEN 'read' THEN 1 ELSE 0 END)
         FROM grants WHERE tenant_id=?1 AND record_type=?2 AND record_id=?3
         AND owner_user_id=?4 AND grantee_user_id=?5 AND revoked_at IS NULL",
        )
        .map_err(|_| unavailable())?;
    let mut rows = scan
        .query(params![tenant, DEFAULT_APP_ID])
        .map_err(|_| unavailable())?;
    let mut result = Vec::new();
    let mut scanned = 0;
    let mut truncated = false;
    while let Some(row) = rows.next().map_err(|_| unavailable())? {
        if scanned == 500 || result.len() == limit {
            truncated = true;
            break;
        }
        scanned += 1;
        let kind: String = row.get(0).map_err(|_| unavailable())?;
        let id: String = row.get(1).map_err(|_| unavailable())?;
        let version: i64 = row.get(2).map_err(|_| unavailable())?;
        let bytes: Vec<u8> = row.get(3).map_err(|_| unavailable())?;
        let packed: PackedRecord = decode_packed(&bytes).map_err(|_| unavailable())?;
        let record = unpack_object_record(schema, &packed).map_err(|_| unavailable())?;
        if record.id != id || record.record_type != kind {
            return Err(unavailable());
        }
        let permission = if let Some(field) = owner_field_for_type(schema, &kind) {
            let Some(owner) = record
                .value
                .as_map()
                .and_then(|pairs| pairs.iter().find(|(k, _)| k.as_str() == Some(field)))
                .and_then(|(_, v)| v.as_str())
                .filter(|v| !v.is_empty())
            else {
                continue;
            };
            if owner == user {
                "owner"
            } else {
                let access: Option<i32> = grants
                    .query_row(params![tenant, kind, id, owner, user], |r| r.get(0))
                    .map_err(|_| unavailable())?;
                match access {
                    Some(2) => "write",
                    Some(1) => "read",
                    _ => continue,
                }
            }
        } else {
            "tenantRead"
        };
        let key = format!("{:x}", Sha256::digest(id.as_bytes()));
        result.push(json!({"type":kind,"idDigest":key,"version":version,"permission":permission}));
    }
    Ok(json!({"items":result,"truncated":truncated}))
}

fn subscriptions(
    dir: &Path,
    schema: &FrickSchema,
    tenant: &str,
    user: &str,
    limit: usize,
) -> Result<Value, CliError> {
    let path = dir.join("subscriptions.json");
    let unknown = json!({"source":"unavailable","active":null});
    if !path.try_exists().map_err(|_| unavailable())? {
        return Ok(unknown);
    }
    let report = read_json(&path, 65536)?;
    if report["tenantId"] != tenant
        || report["userId"] != user
        || report["appId"] != DEFAULT_APP_ID
        || report["schemaHash"] != schema.hash
    {
        return Ok(unknown);
    }
    let observed = report["observedAtMs"].as_u64().ok_or_else(unavailable)?;
    let mut items = Vec::new();
    for name in report["objects"].as_array().ok_or_else(unavailable)? {
        if items.len() == limit {
            break;
        }
        if schema.objects.iter().any(|o| name == &o.name) && !items.contains(name) {
            items.push(name.clone());
        }
    }
    Ok(json!({"source":"clientSnapshot","observedAtMs":observed,"objects":items,"active":null}))
}

pub(super) fn inspect(parsed: &ParsedArgs, out: &mut Output) -> Result<i32, CliError> {
    if !matches!(
        std::env::var("FRICK_ENV").as_deref(),
        Ok("test" | "development") | Err(std::env::VarError::NotPresent)
    ) {
        return Err(CliError::refused("Local development only"));
    }
    let required = |key: &str| {
        parsed
            .flag_str(key)
            .filter(|v| !v.trim().is_empty() && v.len() <= 256)
            .ok_or_else(|| CliError::usage("Supply --tenant-id and --user-id"))
    };
    let tenant = required("tenant-id")?;
    let user = required("user-id")?;
    let limit = parsed
        .flag_str("limit")
        .unwrap_or("20")
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=50).contains(n))
        .ok_or_else(|| CliError::usage("Use --limit 1 through 50"))?;
    let root = super::super::project::root().ok_or_else(unavailable)?;
    let config = root.join(".frick");
    let dir = config.join("local");
    if config.is_symlink()
        || dir.is_symlink()
        || read_json(&config.join("starter.json"), 65536)?["storage"] != "sqlite"
    {
        return Err(unavailable());
    }
    let schema: FrickSchema =
        serde_json::from_value(read_json(&root.join("schema.json"), 16 * 1024 * 1024)?)
            .map_err(|_| unavailable())?;
    frick_protocol::validate_schema(&schema).map_err(|_| unavailable())?;
    let scratch = tempfile::tempdir().map_err(|_| unavailable())?;
    let conn = snapshot(&dir, scratch.path())?;
    let manifest: Vec<u8> = conn
        .query_row(
            "SELECT manifest FROM schema_versions ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .map_err(|_| unavailable())?;
    if decode_packed::<FrickSchema>(&manifest).map_err(|_| unavailable())? != schema {
        return Err(unavailable());
    }
    let records = records(&conn, &schema, tenant, user, limit)?;
    let subscriptions = subscriptions(&dir, &schema, tenant, user, limit)?;
    out.emit(&json!({"ok":true,"command":"inspect local","limit":limit,"records":records,"subscriptions":subscriptions,"policy":"localOwnerAndGrants"}));
    Ok(EXIT_OK)
}
