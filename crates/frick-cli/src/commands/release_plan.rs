//! Read-only, content-addressed single-host plan. No shell, Docker or network.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub(super) fn preview(parsed: &ParsedArgs, out: &mut Output) -> Result<i32, CliError> {
    let root = super::project::root().ok_or_else(|| {
        CliError::failure("deploy.project", "Run deploy plan inside a generated app")
    })?;
    let mut inputs = json!({});
    for key in [
        "image",
        "target",
        "environment",
        "host",
        "port",
        "backup-dir",
    ] {
        inputs[key] = json!(
            parsed
                .flag_str(key)
                .ok_or_else(|| CliError::usage(format!("Missing --{key}")))?
        );
    }
    out.emit(&plan(&root, &inputs)?);
    Ok(EXIT_OK)
}

fn label(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 63
        && !v.starts_with('-')
        && !v.ends_with('-')
        && v.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn validate(inputs: &Value) -> Result<(), CliError> {
    let get = |key: &str| inputs[key].as_str().unwrap_or("");
    let digest = get("image").strip_prefix("sha256:").unwrap_or("");
    let host = get("host");
    let backup = get("backup-dir");
    let port = get("port").parse::<u16>().unwrap_or_default();
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || !label(get("target"))
        || !Path::new(backup).is_absolute()
        || backup == "/"
        || backup.split('/').any(|s| matches!(s, ".." | "."))
        || backup.chars().any(char::is_control)
    {
        return Err(CliError::usage(
            "Supply a sha256 image ID, Docker context label and absolute backup directory",
        ));
    }
    match get("environment") {
        "local" if host == "localhost" && port >= 1024 => Ok(()),
        "production"
            if port == 443
                && host.len() <= 253
                && host.contains('.')
                && host.split('.').all(label)
                && host.parse::<std::net::IpAddr>().is_err() =>
        {
            Ok(())
        }
        _ => Err(CliError::usage(
            "Use local with localhost and port 1024–65535, or production with a DNS name and port 443",
        )),
    }
}

pub(super) fn plan(root: &Path, inputs: &Value) -> Result<Value, CliError> {
    validate(inputs)?;
    let schema: frick_protocol::FrickSchema = fs::read(root.join("schema.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(|| CliError::failure("deploy.schema", "Generate the app schema first"))?;
    let deploy: Value = fs::read(root.join(".frick/deploy.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if frick_protocol::validate_schema(&schema).is_err()
        || deploy["environment"]["FRICK_DB_DRIVER"] != "sqlite"
        || deploy["environment"]["FRICK_DEMO_AUTH_ENABLED"] != "false"
        || deploy["frameworkVersion"] != env!("CARGO_PKG_VERSION")
    {
        return Err(CliError::refused(
            "A version-matched SQLite deployment manifest and valid schema are required",
        ));
    }
    let digest = super::readiness::fingerprint(root)
        .ok_or_else(|| CliError::refused("Cannot fingerprint app inputs"))?;
    let local = inputs["environment"] == "local";
    let mut record = json!({
        "command":"frick deploy plan","formatVersion":1,"ok":true,"inputs":inputs,"appDigest":digest,
        "frameworkVersion":env!("CARGO_PKG_VERSION"),
        "schema":{"id":schema.schema_id,"hash":schema.hash,"revision":schema.schema_revision},
        "topology":"single-host-docker","auth":"password","demoAuth":false,
        "secretRefs":["FRICK_ADMIN_TOKEN"],"tls":if local{"internal CA, loopback only"}else{"public ACME, DNS and inbound 80/443 required"},
        "proxyImage":"caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0",
        "storage":{"driver":"sqlite","persistentVolume":true,"backup":"offline archive on operator-provided off-host mount"},
        "observability":{"readiness":"/ready","logs":"docker logs","externalMonitoring":false},
        "migration":"on startup after snapshot","rollback":"restore previous image only for compatible schemas, otherwise restore snapshot with possible write loss",
        "cost":{"provisionedResources":0,"assumptions":["Existing Docker host and image","Operator pays disk, backup and network usage"]},
        "mutations":[]});
    record["planId"] = json!(format!("{:x}", Sha256::digest(record.to_string())));
    Ok(record)
}

pub(super) fn execute(parsed: &ParsedArgs, out: &mut Output) -> Result<i32, CliError> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let root = super::project::root()
        .ok_or_else(|| CliError::failure("deploy.project", "Run in a generated app"))?;
    let path = parsed
        .flag_str("plan")
        .ok_or_else(|| CliError::usage("Supply --plan <file>"))?;
    let saved: Value = fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(|| CliError::usage("Unreadable deployment plan"))?;
    let current = plan(&root, &saved["inputs"])?;
    if saved != current || parsed.flag_str("confirm") != current["planId"].as_str() {
        return Err(CliError::refused(
            "Plan changed or missing --confirm <planId>. Preview again.",
        ));
    }
    let action = parsed.positional(0).unwrap_or_default();
    let credentials = authorize(action, parsed, &current)?;
    let err = || {
        CliError::failure(
            "deploy.runtime",
            "Check Python 3, Docker context, pinned images and backup directory",
        )
    };
    let schema: Value =
        serde_json::from_slice(&fs::read(root.join("schema.json")).map_err(|_| err())?)
            .map_err(|_| err())?;
    if plan(&root, &saved["inputs"])? != saved {
        return Err(CliError::refused("App changed during preflight"));
    }
    let mut cmd = Command::new("python3");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("FRICK_") {
            cmd.env_remove(k);
        }
    }
    let mut child = cmd
        .args(["-I", "-c", include_str!("../starter/host.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| err())?;
    child
        .stdin
        .take()
        .ok_or_else(err)?
        .write_all(
            json!({"plan":current,"schema":schema,"credentials":credentials,"action":action,"migrations":frick_store::migrations::FRAMEWORK_MIGRATIONS.len()})
                .to_string()
                .as_bytes(),
        )
        .map_err(|_| err())?;
    let result = child.wait_with_output().map_err(|_| err())?;
    let response: Value = serde_json::from_slice(&result.stdout).map_err(|_| err())?;
    if !result.status.success() || response["ok"] != true {
        return Err(CliError::failure_with(
            "deploy.failed",
            "Deployment step failed. Inspect the named resources before retrying.",
            response,
        ));
    }
    out.emit(&response);
    Ok(EXIT_OK)
}
fn authorize(action: &str, parsed: &ParsedArgs, current: &Value) -> Result<Value, CliError> {
    if action == "verify" {
        let token = std::env::var("FRICK_CANARY_TOKEN").unwrap_or_default();
        let snapshot: Value = parsed
            .flag_str("snapshot")
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if token.is_empty() || snapshot["ok"] != true || snapshot["planId"] != current["planId"] {
            return Err(CliError::refused(
                "Set FRICK_CANARY_TOKEN and supply --snapshot from this deployment",
            ));
        }
        return Ok(json!({"token":token,"snapshot":snapshot}));
    }
    if action != "apply" {
        return Ok(Value::Null);
    }
    let admin = std::env::var("FRICK_ADMIN_TOKEN").unwrap_or_default();
    if action == "apply" && (admin.len() < 32 || !admin.bytes().all(|v| v.is_ascii_graphic())) {
        return Err(CliError::refused(
            "Set FRICK_ADMIN_TOKEN to a strong printable token of at least 32 bytes",
        ));
    }
    if action == "apply" && current["inputs"]["environment"] == "production" {
        let mut sink = Vec::new();
        super::readiness::verify(
            parsed,
            &mut Output {
                mode: crate::output::OutputMode::Json,
                stdout: &mut sink,
                stderr: &mut std::io::sink(),
            },
        )?;
        if !parsed.flag_bool_present("initial")
            || std::env::var("FRICK_ALLOWED_ORIGINS").ok()
                != Some(format!(
                    "https://{}",
                    current["inputs"]["host"].as_str().unwrap_or_default()
                ))
            || std::env::var("FRICK_DB_PATH").as_deref() != Ok("/var/lib/frick/app.sqlite")
        {
            return Err(CliError::refused(
                "Initial deployment requires matching HTTPS origin and /var/lib/frick/app.sqlite",
            ));
        }
    }
    Ok(json!({"admin":admin}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immutable_plan() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        fs::create_dir(root.join(".frick")).unwrap();
        fs::write(
            root.join("schema.json"),
            json!(frick_protocol::foundation_schema()).to_string(),
        )
        .unwrap();
        fs::write(root.join(".frick/deploy.json"),json!({"frameworkVersion":env!("CARGO_PKG_VERSION"),"environment":{"FRICK_DB_DRIVER":"sqlite","FRICK_DEMO_AUTH_ENABLED":"false"}}).to_string()).unwrap();
        let mut inputs = json!({"image":format!("sha256:{}","a".repeat(64)),"target":"isolated","environment":"local","host":"localhost","port":"8443","backup-dir":"/backup"});
        let a = plan(root, &inputs).unwrap();
        assert_eq!(a, plan(root, &inputs).unwrap());
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
        inputs["port"] = json!("8444");
        assert_ne!(a["planId"], plan(root, &inputs).unwrap()["planId"]);
        inputs["image"] = json!("frick:latest");
        assert!(plan(root, &inputs).is_err());
    }
}
