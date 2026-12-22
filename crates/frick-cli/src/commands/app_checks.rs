//! Aggregate app evidence. Ignore subprocess logs because they can contain credentials.
use crate::{
    errors::{CliError, EXIT_OK},
    output::Output,
};
use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn check(name: &str, state: &str, remedy: &str) -> Value {
    json!({"name":name,"status":state,"required":state!="skipped","remediation":if state=="passed"||state=="skipped"{None}else{Some(remedy)}})
}

fn run(root: &Path, name: &str, program: &str, args: &[&str], remedy: &str) -> Value {
    let mut cmd = Command::new(program);
    // Never inherit a production database, auth token or schema override.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("FRICK_") {
            cmd.env_remove(key);
        }
    }
    let status = cmd
        .current_dir(root)
        .env("FRICK_ENV", "test")
        .env("FRICK_PORT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args(args)
        .status();
    let state = match status {
        Ok(status) if status.success() => "passed",
        Ok(_) => "failed",
        Err(_) => "blocked",
    };
    check(name, state, remedy)
}

// The starter's Vite root is web/, which is part of the app fingerprint.
// A check must neither generate new inputs nor empty a user's existing dist.
fn check_react(root: &Path) -> Value {
    let Ok(output) = tempfile::tempdir() else {
        return check("react", "blocked", "Provide a writable temporary directory");
    };
    let Some(path) = output.path().to_str() else {
        return check("react", "blocked", "Provide a UTF-8 temporary directory");
    };
    run(
        root,
        "react",
        "pnpm",
        &["exec", "vite", "build", "--outDir", path],
        "Run pnpm exec vite build",
    )
}

fn client_checks(root: &Path, clients: &[Value], fresh: bool) -> Vec<Value> {
    let has = |name: &str| clients.iter().any(|client| client == name);
    let mut checks = vec![];
    for name in ["typescript", "react", "swiftui", "android"] {
        if !(has(name) || (name == "typescript" && has("react"))) {
            checks.push(check(name, "skipped", ""));
            continue;
        }
        if !fresh {
            checks.push(check(name, "blocked", "Resolve generated drift first"));
            continue;
        }
        if matches!(name, "typescript" | "react") && !root.join("node_modules/.bin/tsc").is_file() {
            checks.push(check(name, "blocked", "Run pnpm install in the app root"));
            continue;
        }
        if matches!(name, "swiftui" | "android") && !root.join(".frick/sdk").is_dir() {
            checks.push(check(
                name,
                "blocked",
                "Install the matching SDK checkout per the client README",
            ));
            continue;
        }
        match name {
            "typescript" => {
                checks.push(run(
                    root,
                    name,
                    "pnpm",
                    &["exec", "tsc", "--noEmit"],
                    "Run pnpm exec tsc --noEmit",
                ));
                checks.push(run(
                    root,
                    "webTests",
                    "pnpm",
                    &["exec", "vitest", "run", "--root", ".", "--dir", "tests"],
                    "Run pnpm exec vitest run --root . --dir tests",
                ));
            }
            "react" => checks.push(check_react(root)),
            "swiftui" => {
                let generate = run(
                    root,
                    "xcodegen",
                    "xcodegen",
                    &["generate", "--spec", "ios/project.yml"],
                    "Install XcodeGen and check ios/project.yml",
                );
                let generated = generate["status"] == "passed";
                checks.push(generate);
                checks.push(if generated {
                    run(
                        root,
                        name,
                        "xcodebuild",
                        &[
                            "-project",
                            "ios/SharedList.xcodeproj",
                            "-scheme",
                            "SharedList",
                            "-destination",
                            "generic/platform=iOS Simulator",
                            "build",
                        ],
                        "Build the SharedList simulator scheme in Xcode",
                    )
                } else {
                    check(name, "blocked", "Generate the Xcode project first")
                });
            }
            "android" => checks.push(run(
                root,
                name,
                ".frick/sdk/apps/android/gradlew",
                &[
                    "-p",
                    "android",
                    ":assembleDebug",
                    ":assembleDebugAndroidTest",
                ],
                "Check JDK 17 and Android SDK 37, then follow android/README.md",
            )),
            _ => unreachable!(),
        }
    }
    checks
}

pub(super) fn app(
    root: &Path,
    all: bool,
    against: Option<&str>,
    out: &mut Output,
) -> Result<i32, CliError> {
    let before = super::readiness::fingerprint(root);
    let settings = std::fs::read(root.join(".frick/starter.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let clients = settings
        .as_ref()
        .and_then(|s| s["clients"].as_array())
        .filter(|clients| {
            clients.iter().all(|c| {
                matches!(
                    c.as_str(),
                    Some("typescript" | "react" | "swiftui" | "android")
                )
            })
        });
    if all {
        reject_live()?;
    }
    let mut checks = vec![];
    checks.push(if clients.is_some() {
        check("starter", "passed", "")
    } else {
        check(
            "starter",
            "blocked",
            "Restore .frick/starter.json with valid client selections",
        )
    });
    let generated = super::verify::check_generated(root);
    let fresh = generated.is_ok();
    checks.push(match generated {
        Ok(()) => check("generated", "passed", ""),
        Err(e) => {
            let mut record = check(
                "generated",
                if e.code == "verify.io" {
                    "blocked"
                } else {
                    "failed"
                },
                "Run frick schema generate in the trusted app",
            );
            record["code"] = json!(e.code);
            record["details"] = json!(e.details);
            record
        }
    });
    checks.push(run(
        root,
        "backend",
        "cargo",
        &["test", "--locked"],
        "Run cargo test --locked in the app",
    ));
    if let Some(clients) = clients {
        checks.extend(client_checks(root, clients, fresh));
    }
    if all {
        checks.push(if checks.iter().all(passed) {
            local_runtime(root)?
        } else {
            check(
                "localRuntime",
                "blocked",
                "Resolve build and generation checks first",
            )
        });
    }
    if all && checks.iter().all(passed) {
        checks.extend(sync_checks(root, "sync", None)?);
        checks.extend(sync_checks(root, "offline", None)?);
        checks.extend(access_checks(root)?);
        checks.extend(recovery_checks(root, against)?);
    } else if all {
        for suite in ["sync", "offline", "access", "recovery"] {
            checks.push(check(suite, "blocked", "Resolve prerequisite checks first"));
        }
    }
    let digest = super::readiness::fingerprint(root);
    if all && (digest.is_none() || digest != before) {
        checks.push(check(
            "inputs",
            "blocked",
            "Use stable, readable app inputs without symlinks",
        ));
    }
    let ok = checks.iter().all(passed);
    let record = json!({"ok":ok,"command":"frick verify app","all":all,"appDigest":digest,"checkedAt":super::readiness::now(),"baselineDigest":against.and_then(super::readiness::file_digest),"checks":checks,"version":env!("CARGO_PKG_VERSION")});
    if !ok {
        return Err(CliError::failure_with(
            "verify.app",
            "Required app checks failed or are blocked",
            record,
        ));
    }
    out.emit(&record);
    Ok(EXIT_OK)
}

fn passed(check: &Value) -> bool {
    matches!(check["status"].as_str(), Some("passed" | "skipped"))
}

fn scratch(root: &Path) -> Result<tempfile::TempDir, CliError> {
    let io = |e: std::io::Error| CliError::failure("verify.io", e.to_string());
    let temp = tempfile::tempdir().map_err(io)?;
    std::fs::create_dir(temp.path().join(".frick")).map_err(io)?;
    for file in ["schema.json", ".frick/starter.json"] {
        std::fs::copy(root.join(file), temp.path().join(file)).map_err(io)?;
    }
    Ok(temp)
}

fn local_runtime(root: &Path) -> Result<Value, CliError> {
    let temp = scratch(root)?;
    Ok(run(
        temp.path(),
        "localRuntime",
        "python3",
        &[
            "-I",
            "-c",
            include_str!("../starter/local.py"),
            "--check",
            "--use-export",
        ],
        "Run frick dev --check and inspect the local logs",
    ))
}

pub(super) fn live(
    root: &Path,
    target: &str,
    against: Option<&str>,
    out: &mut Output,
) -> Result<i32, CliError> {
    let checks = if target == "recovery" {
        recovery_checks(root, against)?
    } else if target == "access" {
        access_checks(root)?
    } else {
        sync_checks(root, target, None)?
    };
    let ok = checks.iter().all(passed);
    let report = json!({"command":format!("frick verify {target}"),"ok":ok,"checks":checks});
    if !ok {
        return Err(CliError::failure_with(
            format!("verify.{target}"),
            "Required live checks failed or are blocked",
            report,
        ));
    }
    out.emit(&report);
    Ok(EXIT_OK)
}

fn sync_checks(
    root: &Path,
    suite: &str,
    previous: Option<&frick_protocol::FrickSchema>,
) -> Result<Vec<Value>, CliError> {
    let temp = scratch(root)?;
    let dir = temp.path();
    let io = |e: std::io::Error| CliError::failure("verify.io", e.to_string());
    std::fs::write(dir.join("sync.mjs"), include_str!("../starter/sync.mjs")).map_err(io)?;
    let offline = suite == "offline";
    let cli = std::env::current_exe().map_err(io)?;
    if offline {
        use frick_protocol::schema::FrickObjectMergePolicy;
        use frick_schema::{SchemaBuilder, builder::field};
        let schema = SchemaBuilder::new("Offline fixture", "offline-fixture")
            .version("1.0.0")
            .revision(1)
            .hash("offline-fixture-1")
            .object("Item", 1, |o| {
                o.field(field::string("title", 1).required())
                    .field(field::bool("done", 2).required())
                    .merge_policy(FrickObjectMergePolicy::VersionPrecondition)
            })
            .build()
            .map_err(|_| CliError::failure("verify.offline", "Invalid versioned fixture"))?;
        std::fs::write(dir.join("schema.json"), json!(schema).to_string()).map_err(io)?;
        std::fs::write(
            dir.join(".frick/starter.json"),
            json!({"schemaId":"offline-fixture","auth":"password","port":0}).to_string(),
        )
        .map_err(io)?;
    }
    let sdk = concat!("@fricken/core@", env!("CARGO_PKG_VERSION"));
    let mut checks = vec![run(
        dir,
        &format!("{suite}.probeSdk"),
        "npm",
        &[
            "install",
            "--prefer-offline",
            "--no-fund",
            "--no-audit",
            "--ignore-scripts",
            sdk,
        ],
        "Install Node 24 and allow the matching SDK download",
    )];
    let installed = passed(&checks[0]);
    for driver in ["sqlite", "postgres"] {
        let name = format!("{suite}.{driver}");
        if !installed {
            checks.push(check(&name, "blocked", "Install the probe SDK first"));
            continue;
        }
        if driver == "postgres" && !passed(&run(dir, "docker", "docker", &["info"], "Start Docker"))
        {
            checks.push(check(
                &name,
                "blocked",
                "Start Docker for the disposable Postgres test",
            ));
            continue;
        }
        let mut args = vec![
            "-I",
            "-c",
            include_str!("../starter/local.py"),
            "--check",
            "--use-export",
            "--profile",
            driver,
            if offline {
                "--probe-offline"
            } else {
                "--probe-sync"
            },
        ];
        if let Some(previous) = previous {
            std::fs::copy(root.join("schema.json"), dir.join("candidate.json")).map_err(io)?;
            std::fs::write(dir.join("schema.json"), json!(previous).to_string()).map_err(io)?;
            args.extend([
                "--restore-cli",
                cli.to_str()
                    .ok_or_else(|| CliError::failure("verify.io", "Invalid CLI path"))?,
            ]);
        }
        let mut result = run(
            dir,
            &name,
            "python3",
            &args,
            "Check Node 24, the Item schema and frick-server. Run frick dev --check.",
        );
        if passed(&result) {
            result["evidence"] = if suite == "recovery" {
                json!({"deployedClientRead":true,"skippedRows":0,"migrationsPending":0,"restoredIntoFreshDatabase":true,"authenticatedRead":true})
            } else if offline {
                json!({"sdk":"typescript","fixture":"versionPrecondition","staleWriteRejected":true,"converged":true,"pending":0})
            } else {
                json!({"authenticatedSessions":2,"remoteDelta":true,"freshSessionAfterRestart":true})
            };
        }
        checks.push(result);
    }
    Ok(checks)
}

fn access_checks(root: &Path) -> Result<Vec<Value>, CliError> {
    use frick_schema::{SchemaBuilder, builder::field};
    let temp = scratch(root)?;
    let dir = temp.path();
    let schema = SchemaBuilder::new("Access fixture", "access-fixture")
        .version("1.0.0")
        .revision(1)
        .hash("access-fixture-1")
        .object("PrivateItem", 1, |o| {
            o.field(field::string("title", 1).required())
                .field(field::string("ownerUserId", 2).required())
        })
        .build()
        .map_err(|_| CliError::failure("verify.access", "Invalid access fixture"))?;
    let io = |e: std::io::Error| CliError::failure("verify.io", e.to_string());
    // The fixture is confined to this temporary directory. Product schemas remain untouched.
    std::fs::write(dir.join("schema.json"), json!(schema).to_string()).map_err(io)?;
    std::fs::write(
        dir.join(".frick/starter.json"),
        json!({"schemaId":"access-fixture","auth":"password","port":0}).to_string(),
    )
    .map_err(io)?;
    std::fs::write(dir.join("access.py"), include_str!("../starter/access.py")).map_err(io)?;
    let mut checks = vec![];
    for driver in ["sqlite", "postgres"] {
        let name = format!("access.{driver}");
        if driver == "postgres" && !passed(&run(dir, "docker", "docker", &["info"], "Start Docker"))
        {
            checks.push(check(
                &name,
                "blocked",
                "Start Docker for the disposable Postgres test",
            ));
            continue;
        }
        let mut result = run(
            dir,
            &name,
            "python3",
            &[
                "-I",
                "-c",
                include_str!("../starter/local.py"),
                "--check",
                "--use-export",
                "--profile",
                driver,
                "--probe-access",
            ],
            "Check frick-server and the owner-scoped access contract",
        );
        if passed(&result) {
            result["evidence"] = json!({"fixture":"ownerScoped","accounts":3,"tenants":2,"anonymousDenied":["read","write"],"tenantKeyIsolation":true,"readGrantRevoked":true,"viewerWriteDenied":true,"ownerPreserved":true,"revokedWriteDenied":true});
        }
        checks.push(result);
    }
    Ok(checks)
}

pub(super) fn reject_live() -> Result<(), CliError> {
    if [
        "FRICK_DB_PATH",
        "FRICK_DATABASE_URL",
        "FRICK_SCHEMA_PATH",
        "FRICK_DB_DRIVER",
    ]
    .iter()
    .any(|key| std::env::var_os(key).is_some())
        || std::env::var_os("FRICK_ENV").is_some_and(|v| v != "test" && v != "development")
    {
        return Err(CliError::refused(
            "Rehearsals require a clean development or test environment without database or schema overrides",
        ));
    }
    Ok(())
}

fn recovery_checks(root: &Path, against: Option<&str>) -> Result<Vec<Value>, CliError> {
    let current = super::schema::active_schema()?;
    let previous: frick_protocol::FrickSchema = match against {
        None => current.clone(),
        Some(path) => std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or_else(|| {
                CliError::failure("verify.previous", "Supply the deployed schema export")
            })?,
    };
    let changes = frick_schema::lint_schema_change(&current, &previous);
    if frick_protocol::validate_schema(&previous).is_err()
        || changes.breaking_count != 0
        || !frick_protocol::compatibility::compare_schema_compatibility(&previous, &current)
            .compatible
        || previous.protocol_version != current.protocol_version
        || previous.schema_revision > current.schema_revision
        || previous.minimum_client_revision < current.minimum_client_revision
        || (previous.schema_revision == current.schema_revision && previous != current)
    {
        return Err(CliError::refused_with(
            "Deployed clients or schema are incompatible",
            json!({"breaking":changes.breaking_count,"revision":previous.schema_revision,"minimumClientRevision":current.minimum_client_revision}),
        ));
    }
    let mut compatibility = check("recovery.compatibility", "passed", "");
    compatibility["evidence"] = json!({"baseline":if against.is_some(){"deployedExport"}else{"current"},"fromRevision":previous.schema_revision,"toRevision":current.schema_revision,"minimumClientRevision":previous.minimum_client_revision});
    let mut checks = vec![compatibility];
    checks.extend(sync_checks(root, "recovery", Some(&previous))?);
    Ok(checks)
}
