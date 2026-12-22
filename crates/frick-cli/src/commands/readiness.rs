//! Local release evidence. No app code runs with production settings.
use super::app_checks::check;
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub(super) fn file_digest(path: &str) -> Option<String> {
    Some(format!("{:x}", Sha256::digest(fs::read(path).ok()?)))
}

pub(super) fn fingerprint(root: &Path) -> Option<String> {
    fn hash(root: &Path, path: &Path, h: &mut Sha256) -> Option<()> {
        let meta = path.symlink_metadata().ok()?;
        if meta.is_dir() {
            let mut entries = fs::read_dir(path)
                .ok()?
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            entries.sort_by_key(std::fs::DirEntry::file_name);
            for e in entries {
                let name = e.file_name();
                let name = name.to_str()?;
                if matches!(
                    name,
                    ".gradle" | ".kotlin" | "build" | "DerivedData" | ".build"
                ) || name.ends_with(".xcodeproj")
                {
                    continue;
                }
                hash(root, &e.path(), h)?;
            }
        } else if meta.is_file() {
            h.update(path.strip_prefix(root).ok()?.to_str()?.as_bytes());
            h.update([0]);
            h.update(Sha256::digest(fs::read(path).ok()?));
        } else {
            return None;
        }
        Some(())
    }
    let mut h = Sha256::new();
    for file in [
        "Cargo.toml",
        "Cargo.lock",
        "frick.config.json",
        ".frick/starter.json",
        ".frick/deploy.json",
        "schema.json",
        "generated",
        "src",
        "tests",
        "web",
        "android",
        "ios",
        "package.json",
        "pnpm-lock.yaml",
        "vite.config.mjs",
        "tsconfig.json",
    ] {
        let path = root.join(file);
        if path.symlink_metadata().is_ok() {
            hash(root, &path, &mut h)?;
        }
    }
    Some(format!("{:x}", h.finalize()))
}

fn read(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn fresh(report: &Value, time: u64) -> bool {
    report["checkedAt"]
        .as_u64()
        .and_then(|at| time.checked_sub(at))
        .is_some_and(|age| age <= 86400)
}

pub(super) fn verify(parsed: &ParsedArgs, out: &mut Output) -> Result<i32, CliError> {
    let root = super::project::root().ok_or_else(|| {
        CliError::failure("verify.projectMissing", "Run readiness in a generated app")
    })?;
    let report = parsed
        .flag_str("evidence")
        .map(|p| read(Path::new(p)))
        .unwrap_or_default();
    let starter = read(&root.join(".frick/starter.json"));
    let deploy = read(&root.join(".frick/deploy.json"));
    let package = read(&root.join("package.json"));
    let version = env!("CARGO_PKG_VERSION");
    let mut checks = vec![];
    let mut require = |name: &str, ok: bool, fix: &str| {
        checks.push(check(name, if ok { "passed" } else { "blocked" }, fix));
    };
    let digest = fingerprint(&root);
    require(
        "evidence",
        report["command"] == "frick verify app"
            && report["all"] == true
            && report["ok"] == true
            && digest.is_some()
            && report["appDigest"] == json!(digest)
            && fresh(&report, now()),
        "Run frick verify --all on these inputs within 24 hours",
    );
    let initial = parsed.flag_bool_present("initial");
    let baseline = parsed.flag_str("against").and_then(file_digest);
    require(
        "baseline",
        if initial {
            parsed.flag_str("against").is_none() && report["baselineDigest"].is_null()
        } else {
            baseline.is_some() && report["baselineDigest"] == json!(baseline)
        },
        "Supply the rehearsed --against export or --initial on first deployment",
    );
    let lock = fs::read_to_string(root.join("Cargo.lock")).unwrap_or_default();
    let rust = ["schema", "codegen", "protocol"]
        .iter()
        .all(|name| lock.contains(&format!("name = \"frick-{name}\"\nversion = \"{version}\"")));
    let clients = starter["clients"].as_array().cloned().unwrap_or_default();
    let web = clients.iter().any(|v| v == "typescript" || v == "react");
    let npm = !web
        || ["core", "protocol", "react"].iter().all(|name| {
            (*name == "react" && !clients.contains(&json!("react")))
                || package["dependencies"][format!("@fricken/{name}")] == version
        });
    require(
        "versions",
        report["version"] == version
            && starter["frameworkVersion"] == version
            && deploy["frameworkVersion"] == version
            && rust
            && npm,
        "Align CLI, starter, deployment, Cargo and selected web packages",
    );
    let rows = report["checks"].as_array().cloned().unwrap_or_default();
    for name in required_checks(&clients, web) {
        let mut matched = rows.iter().filter(|r| r["name"] == name);
        require(
            name,
            matched
                .next()
                .is_some_and(|r| r["status"] == "passed" && r["required"] == true)
                && matched.next().is_none(),
            "Regenerate complete passing verification evidence",
        );
    }
    require(
        "environment",
        environment_valid(&deploy, &starter),
        "Check production settings, explicit storage, HTTPS origins and admin token in the deployment environment",
    );
    let ok = checks.iter().all(|r| r["status"] == "passed");
    let result = json!({"command":"frick verify readiness","ok":ok,"checks":checks,"appDigest":digest,"liveDeploymentVerified":false});
    if !ok {
        return Err(CliError::failure_with(
            "verify.readiness",
            "Production readiness is blocked",
            result,
        ));
    }
    out.emit(&result);
    Ok(EXIT_OK)
}

fn environment_valid(deploy: &Value, starter: &Value) -> bool {
    let env = &deploy["environment"];
    let input = |k: &str| std::env::var(k).unwrap_or_default();
    let origins = input("FRICK_ALLOWED_ORIGINS");
    let admin = input("FRICK_ADMIN_TOKEN");
    let driver = input("FRICK_DB_DRIVER");
    let config = frick_server::load_frick_config(&frick_server::config::ProcessEnv);
    config.is_ok()
        && input("FRICK_ENV") == "production"
        && input("FRICK_DEMO_AUTH_ENABLED") == "false"
        && admin.trim().len() >= 32
        && origins
            .split(',')
            .all(|v| v.trim().starts_with("https://") && !v.contains('*'))
        && env["FRICK_ENV"] == "production"
        && env["FRICK_DEMO_AUTH_ENABLED"] == "false"
        && env["FRICK_DB_DRIVER"] == driver
        && starter["storage"] == driver
        && match driver.as_str() {
            "sqlite" => Path::new(&input("FRICK_DB_PATH")).is_absolute(),
            "postgres" => {
                input("FRICK_DATABASE_URL").starts_with("postgres://")
                    || input("FRICK_DATABASE_URL").starts_with("postgresql://")
            }
            _ => false,
        }
}

#[test]
fn evidence_expires() {
    let r = json!({"checkedAt":100});
    assert!(fresh(&r, 86500));
    assert!(!fresh(&r, 86501));
    assert!(!fresh(&r, 99));
    assert!(!fresh(&Value::Null, 100));
}

fn required_checks(clients: &[Value], web: bool) -> Vec<&'static str> {
    let mut required = vec![
        "starter",
        "generated",
        "backend",
        "localRuntime",
        "sync.sqlite",
        "sync.postgres",
        "offline.sqlite",
        "offline.postgres",
        "access.sqlite",
        "access.postgres",
        "recovery.compatibility",
        "recovery.sqlite",
        "recovery.postgres",
    ];
    if web {
        required.extend(["typescript", "webTests"]);
    }
    for client in ["react", "swiftui", "android"] {
        if clients.iter().any(|c| c == client) {
            required.push(client);
        }
    }
    required
}
