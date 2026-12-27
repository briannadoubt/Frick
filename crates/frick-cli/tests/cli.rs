//! Black-box tests for the `frick` CLI — the Rust mirror of
//! `apps/cli/tests/cli.test.ts`. Each test drives [`frick_cli::run`] in-process
//! with captured stdout/stderr buffers and asserts the JSON record + exit code,
//! exactly the contract a downstream automation script would observe.

use base64::Engine as _;
use serde_json::{Value, json};
use tempfile::TempDir;

struct CliResult {
    exit_code: i32,
    stdout: String,
    stderr: String,
}

async fn run_cli(args: &[&str]) -> CliResult {
    let owned: Vec<String> = args.iter().map(ToString::to_string).collect();
    let mut stdout: Vec<u8> = Vec::new();
    let mut stderr: Vec<u8> = Vec::new();
    let exit_code = frick_cli::run(&owned, &mut stdout, &mut stderr).await;
    CliResult {
        exit_code,
        stdout: String::from_utf8(stdout).expect("utf8 stdout"),
        stderr: String::from_utf8(stderr).expect("utf8 stderr"),
    }
}

fn parse_first_json(text: &str) -> Value {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .expect("a JSON line");
    serde_json::from_str(line).expect("valid JSON line")
}

fn parse_last_json(text: &str) -> Value {
    let line = text
        .lines()
        .rfind(|l| !l.trim().is_empty())
        .expect("a JSON line");
    serde_json::from_str(line).expect("valid JSON line")
}

fn db_path(dir: &TempDir) -> String {
    dir.path()
        .join("frick.sqlite")
        .to_string_lossy()
        .into_owned()
}

async fn migrate_up(db: &str) {
    let result = run_cli(&["migrate", "up", "--db-path", db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 0, "migrate up: {}", result.stderr);
}

// ---- --help -----------------------------------------------------------------

#[tokio::test]
async fn help_lists_available_commands() {
    let result = run_cli(&["--help"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    let names: Vec<&str> = body["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    for expected in [
        "doctor",
        "migrate",
        "tenants",
        "schema",
        "reset",
        "inspect",
        "verify",
        "dev",
        "deploy",
        "dashboard",
        "mcp",
    ] {
        assert!(names.contains(&expected), "missing {expected}");
    }
}

#[tokio::test]
async fn no_command_emits_help() {
    let result = run_cli(&[]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert!(body["commands"].is_array());
}

// ---- mcp --------------------------------------------------------------------

#[tokio::test]
async fn mcp_print_config() {
    let result = run_cli(&[
        "mcp",
        "--print-config",
        "--endpoint",
        "http://127.0.0.1:4199",
        "--tenant",
        "tenant-dev",
        "--user",
        "user-ada",
    ])
    .await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["transport"], "stdio");
    assert_eq!(body["command"], "frick");
    assert_eq!(body["endpoint"], "http://127.0.0.1:4199");
    assert_eq!(body["readonly"], true);
    let args: Vec<&str> = body["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(args.contains(&"mcp"));
    assert!(args.contains(&"--endpoint"));
    assert!(args.contains(&"--tenant"));
    assert!(args.contains(&"tenant-dev"));
}

// ---- dashboard --------------------------------------------------------------

#[tokio::test]
async fn dashboard_rejects_invalid_port() {
    let result = run_cli(&["dashboard", "--port", "nope"]).await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.usage");
    assert!(err["error"]["message"].as_str().unwrap().contains("--port"));
}

// ---- dev --------------------------------------------------------------------

#[tokio::test]
async fn dev_redpanda_plan() {
    let result = run_cli(&["dev", "--profile", "redpanda", "--dry-run"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["command"], "dev");
    assert_eq!(body["profile"], "redpanda");
    assert_eq!(body["broker"]["platformEventsConnected"], false);
    assert_eq!(body["env"]["FRICK_PLATFORM_EVENTS_DRIVER"], "sqlite");
    assert_eq!(body["started"], false);
}

#[tokio::test]
async fn preview_only_commands_reject_execution() {
    for args in [
        &["dev"][..],
        &["dev", "--profile", "redpanda"],
        &["deploy"],
        &["deploy", "--profile", "lightweight"],
        &["deploy", "image", "--push"],
        &["deploy", "--dry-run=false"],
    ] {
        let result = run_cli(args).await;
        assert_eq!(result.exit_code, 1, "{args:?}");
        assert!(result.stdout.is_empty());
        let err = parse_last_json(&result.stderr);
        assert_eq!(err["error"]["code"], "cli.unsupported");
        assert_eq!(err["error"]["details"]["executed"], false);
        assert_eq!(err["error"]["details"]["previewFlag"], "--dry-run");
    }
}

#[tokio::test]
async fn dev_sqlite_plan() {
    let result = run_cli(&["dev", "--dry-run"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["profile"], "sqlite");
    assert_eq!(body["dryRun"], true);
    assert_eq!(body["steps"][0], "cargo run -p frick-server");
    assert!(body.get("composeFile").is_none() || body["composeFile"].is_null());
    assert_eq!(body["env"]["FRICK_PLATFORM_EVENTS_DRIVER"], "sqlite");
}

#[tokio::test]
async fn dev_rejects_unknown_profile() {
    let result = run_cli(&["dev", "--profile", "nope", "--dry-run"]).await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.usage");
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--profile")
    );
}

// ---- deploy -----------------------------------------------------------------

#[tokio::test]
async fn deploy_compose_plan() {
    let result = run_cli(&["deploy", "--profile", "compose", "--dry-run"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["command"], "deploy");
    assert_eq!(body["profile"], "compose");
    assert_eq!(body["composeFiles"].as_array().unwrap().len(), 1);
    assert!(
        body["composeFiles"][0]
            .as_str()
            .unwrap()
            .contains("ops/deploy/compose.yaml")
    );
    assert_eq!(body["env"]["FRICK_ENV"], "production");
    assert_eq!(
        body["env"]["FRICK_PLATFORM_EVENTS_KAFKA_BROKERS"],
        "redpanda:9092"
    );
    assert_eq!(
        body["env"]["FRICK_OTEL_EXPORTER_OTLP_ENDPOINT"],
        "http://otel-collector:4318"
    );
    assert_eq!(
        body["services"],
        serde_json::json!(["frick-server", "redpanda", "otel-collector"])
    );
    assert_eq!(body["started"], false);
}

#[tokio::test]
async fn deploy_lightweight_plan() {
    let result = run_cli(&["deploy", "--profile", "lightweight", "--dry-run"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["profile"], "lightweight");
    assert!(
        body["composeFiles"][0]
            .as_str()
            .unwrap()
            .contains("ops/deploy/lightweight.compose.yaml")
    );
    assert_eq!(body["env"]["FRICK_PLATFORM_EVENTS_DRIVER"], "sqlite");
    assert_eq!(body["env"]["FRICK_OTEL_ENABLED"], "false");
    assert_eq!(body["services"], serde_json::json!(["frick-server"]));
}

#[tokio::test]
async fn deploy_image_plan() {
    let result = run_cli(&["deploy", "image", "--dry-run"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["command"], "deploy");
    assert_eq!(body["action"], "image");
    assert_eq!(body["dryRun"], true);
    assert_eq!(body["built"], false);
    assert_eq!(body["tag"], "frick-server:latest");
    assert_eq!(body["push"], false);
    assert!(
        body["dockerfile"]
            .as_str()
            .unwrap()
            .contains("ops/deploy/server.Dockerfile")
    );
    let steps: Vec<&str> = body["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        steps.contains(&"docker build -f ops/deploy/server.Dockerfile -t frick-server:latest .")
    );
}

#[tokio::test]
async fn deploy_image_custom_inputs() {
    let result = run_cli(&[
        "deploy",
        "image",
        "--tag",
        "registry.example.com/frick/app:abc123",
        "--dockerfile",
        "ops/deploy/server.Dockerfile",
        "--context",
        ".",
        "--push",
        "--dry-run",
    ])
    .await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["tag"], "registry.example.com/frick/app:abc123");
    assert_eq!(body["push"], true);
    let steps: Vec<&str> = body["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(steps.contains(&"docker push registry.example.com/frick/app:abc123"));
}

#[tokio::test]
async fn deploy_rejects_unknown_action() {
    let result = run_cli(&["deploy", "unknown", "--dry-run"]).await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.usage");
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .contains("deploy action")
    );
}

#[tokio::test]
async fn deploy_image_rejects_flag_without_value() {
    let result = run_cli(&["deploy", "image", "--tag", "--dry-run"]).await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.usage");
    assert!(err["error"]["message"].as_str().unwrap().contains("--tag"));
}

#[tokio::test]
async fn deploy_image_rejects_extra_positionals() {
    let result = run_cli(&["deploy", "image", "extra", "--dry-run"]).await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.usage");
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .contains("deploy image")
    );
}

// ---- schema -----------------------------------------------------------------

#[tokio::test]
async fn schema_check_emits_identity() {
    let result = run_cli(&["schema", "check"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert!(body["schemaId"].is_string());
    assert!(body["schemaHash"].is_string());
}

#[tokio::test]
async fn schema_export_stdout_emits_loadable_schema() {
    let result = run_cli(&["schema", "export"]).await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    // Without --out the whole stdout is the pretty-printed schema document
    // itself (the on-disk `schema.json` shape), not a one-line summary record.
    let body: Value = serde_json::from_str(result.stdout.trim()).expect("schema JSON on stdout");
    assert!(body["schemaId"].is_string());
    // The schema document's identity hash lives under `hash` (not the
    // `schemaHash` alias used by the `--out` summary record).
    assert!(body["hash"].is_string());
    // It must carry the framework's primitive arrays (camelCase fields).
    assert!(body["objects"].is_array());
    assert!(body["projections"].is_array());

    // The emitted JSON round-trips: it parses back into a `FrickSchema` that
    // validates, and its identity matches the document the CLI printed.
    let schema: frick_protocol::FrickSchema =
        serde_json::from_str(result.stdout.trim()).expect("schema parses as FrickSchema");
    frick_protocol::validate_schema(&schema).expect("exported schema validates");
    assert_eq!(json!(schema.schema_id), body["schemaId"]);
}

#[tokio::test]
async fn schema_export_out_writes_file_and_summary() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("schema.json");
    let result = run_cli(&["schema", "export", "--out", out.to_str().unwrap()]).await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);

    let body = parse_first_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["out"], out.to_str().unwrap());
    assert!(body["schemaId"].is_string());
    assert!(body["schemaHash"].is_string());
    assert!(body["bytes"].as_u64().unwrap() > 0);

    // The written file is the schema document, whose identity matches the
    // summary record (the document keys the hash as `hash`; the summary aliases
    // it to `schemaHash`).
    let written = std::fs::read_to_string(&out).unwrap();
    let parsed: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(parsed["schemaId"], body["schemaId"]);
    assert_eq!(parsed["hash"], body["schemaHash"]);
}

#[tokio::test]
async fn schema_generate_writes_native_artifacts() {
    use frick_cli::commands::schema::write_native_artifacts;
    use frick_cli::output::{Output, OutputMode};

    // The canonical client artifacts `frick schema generate` writes (FR-261).
    // We target a temp root so the committed files are never mutated, then
    // assert the bytes match the committed tree exactly (byte-identical
    // regeneration ⇒ clean `git diff`).
    const ARTIFACTS: &[&str] = &[
        "packages/swift/Sources/FrickSwift/Generated/FrickGenerated.swift",
        "apps/android/frick/src/main/java/dev/frick/client/FrickGenerated.kt",
        "packages/core/src/generated/bindings.ts",
        "packages/core/src/generated/errors.ts",
    ];
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    let temp_root = TempDir::new().unwrap();
    let mut stdout: Vec<u8> = Vec::new();
    let mut stderr: Vec<u8> = Vec::new();
    let mut out = Output {
        mode: OutputMode::Json,
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let code = write_native_artifacts(temp_root.path(), &mut out).expect("generate writes");
    assert_eq!(code, 0);

    let body: Value = serde_json::from_str(String::from_utf8(stdout).unwrap().trim()).unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(body["command"], "frick schema generate");
    let written: Vec<String> = body["written"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(written.len(), ARTIFACTS.len());

    for rel in ARTIFACTS {
        let generated = temp_root.path().join(rel);
        assert!(generated.exists(), "missing generated {rel}");
        // The swift file is the headline artifact; assert it carries the
        // generated marker, then prove byte-identity for every file.
        let bytes = std::fs::read(&generated).unwrap();
        let committed = std::fs::read(repo_root.join(rel)).unwrap();
        assert_eq!(bytes, committed, "{rel} drifted from the committed tree");
        assert!(
            written.iter().any(|p| p.replace('\\', "/").ends_with(rel)),
            "written list missing {rel}"
        );
    }

    // Spot-check the Swift artifact's content explicitly (the assignment's
    // named acceptance check), not just byte-equality.
    let swift = std::fs::read_to_string(
        temp_root
            .path()
            .join("packages/swift/Sources/FrickSwift/Generated/FrickGenerated.swift"),
    )
    .unwrap();
    assert!(swift.contains("Generated by @fricken/protocol"));
    assert!(swift.contains("public enum FrickSchema"));
    assert!(swift.ends_with('\n'));
}

// ---- verify -----------------------------------------------------------------

#[tokio::test]
async fn verify_clean_tree_exits_zero() {
    let result = run_cli(&["verify"]).await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["command"], "frick verify (native)");
    let targets: Vec<&str> = body["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(targets.contains(&"swift"));
    assert!(targets.contains(&"kotlin"));
    assert!(targets.contains(&"typescript"));
}

/// Force the drift path (exit 1) deterministically by pointing the gate at a
/// temp fixture root whose snapshots are copied from the committed goldens with
/// one deliberately corrupted — so the real fixtures are never mutated.
#[tokio::test]
async fn verify_drift_exits_one() {
    use frick_cli::output::{Output, OutputMode};

    // The six golden snapshots `frick verify` compares, relative to the root.
    const FIXTURES: &[&str] = &[
        "conformance/fixtures/codegen/swift/foundation.swift",
        "conformance/fixtures/codegen/swift/error-enum.swift",
        "conformance/fixtures/codegen/kotlin/foundation.kt",
        "conformance/fixtures/codegen/kotlin/error-enum.kt",
        "conformance/fixtures/codegen/typescript/foundation-bindings.ts",
        "conformance/fixtures/codegen/typescript/errors.ts",
    ];
    // Resolve the committed goldens the same way the gate does (repo root).
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    let temp_root = TempDir::new().unwrap();
    let corrupt = "conformance/fixtures/codegen/swift/foundation.swift";
    for fixture in FIXTURES {
        let dest = temp_root.path().join(fixture);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        if *fixture == corrupt {
            // Deliberately wrong bytes ⇒ the generated swift artifact drifts.
            std::fs::write(&dest, "// drifted golden snapshot\n").unwrap();
        } else {
            std::fs::copy(repo_root.join(fixture), &dest).unwrap();
        }
    }

    let mut stdout: Vec<u8> = Vec::new();
    let mut stderr: Vec<u8> = Vec::new();
    let mut out = Output {
        mode: OutputMode::Json,
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let error = frick_cli::commands::verify::verify_with_fixture_root(temp_root.path(), &mut out)
        .expect_err("drift must return an error");
    assert_eq!(error.exit_code, 1);
    assert_eq!(error.code, "verify.drift");
    // The drift detail names the corrupted target (swift).
    let drift = error.details.expect("drift details")["drift"]
        .as_array()
        .expect("drift array")
        .iter()
        .map(|d| d["target"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert!(
        drift.contains(&"swift".to_string()),
        "drift targets: {drift:?}"
    );
}

// ---- migrate ----------------------------------------------------------------

#[tokio::test]
async fn migrate_status_fresh_all_pending() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    let result = run_cli(&[
        "migrate",
        "status",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 0);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["applied"].as_array().unwrap().len(), 0);
    assert!(!body["pending"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn migrate_up_then_status_applied() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    let up = run_cli(&["migrate", "up", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(up.exit_code, 0);
    let up_body = parse_last_json(&up.stdout);
    assert!(!up_body["applied"].as_array().unwrap().is_empty());

    let status = run_cli(&[
        "migrate",
        "status",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(status.exit_code, 0);
    let body = parse_last_json(&status.stdout);
    assert!(!body["applied"].as_array().unwrap().is_empty());
    assert_eq!(body["pending"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn migrate_up_production_requires_confirm() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    let result = run_cli(&["migrate", "up", "--db-path", &db, "--env", "production"]).await;
    assert_eq!(result.exit_code, 3);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.refused");
}

// ---- doctor -----------------------------------------------------------------

#[tokio::test]
async fn doctor_green_after_migrate() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&["doctor", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["schema"]["ok"], true);
    assert_eq!(body["db"]["ok"], true);
}

#[tokio::test]
async fn doctor_db_failure() {
    let result = run_cli(&[
        "doctor",
        "--db-path",
        "/this/path/does/not/exist/frick.sqlite",
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 1);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], false);
    assert_eq!(body["db"]["ok"], false);
}

// ---- reset ------------------------------------------------------------------

#[tokio::test]
async fn reset_dev_succeeds() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&["reset", "--dev", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
}

#[tokio::test]
async fn reset_refuses_without_dev() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    let result = run_cli(&["reset", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 3);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.refused");
}

#[tokio::test]
async fn reset_refuses_production() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    let result = run_cli(&["reset", "--dev", "--db-path", &db, "--env", "production"]).await;
    assert_eq!(result.exit_code, 3);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.refused");
}

// ---- tenants ----------------------------------------------------------------

#[tokio::test]
async fn tenants_list_shows_default() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&["tenants", "list", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_last_json(&result.stdout);
    let ids: Vec<&str> = body["tenants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["tenantId"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"_default"));
}

#[tokio::test]
async fn tenants_create_inserts_row() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let created = run_cli(&[
        "tenants",
        "create",
        "tenant-x",
        "--display-name",
        "Tenant X",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(created.exit_code, 0);
    let body = parse_last_json(&created.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["tenant"]["tenantId"], "tenant-x");

    let list = run_cli(&["tenants", "list", "--db-path", &db, "--env", "development"]).await;
    let list_body = parse_last_json(&list.stdout);
    let ids: Vec<&str> = list_body["tenants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["tenantId"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"tenant-x"));
}

#[tokio::test]
async fn tenants_create_duplicate_is_exists_error() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let _ = run_cli(&[
        "tenants",
        "create",
        "dup",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    let again = run_cli(&[
        "tenants",
        "create",
        "dup",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(again.exit_code, 1);
    let err = parse_last_json(&again.stderr);
    assert_eq!(err["error"]["code"], "tenants.exists");
}

#[tokio::test]
async fn tenants_set_push_unsupported_platform() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&[
        "tenants",
        "set-push",
        "_default",
        "--platform",
        "carrier-pigeon",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.usage");
}

#[tokio::test]
async fn tenants_set_push_webpush_round_trip() {
    use frick_server::push::credentials::{FixedCredentialEnv, load_web_push_credentials};
    use frick_store::{FrickStore, FrickStoreOptions};

    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;

    let key = base64::engine::general_purpose::STANDARD.encode([7_u8; 32]);
    // SAFETY: single push test; no other test reads FRICK_PUSH_CRED_KEY.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("FRICK_PUSH_CRED_KEY", &key);
    }

    let pem = "-----BEGIN PRIVATE KEY-----\nMIGfake\n-----END PRIVATE KEY-----\n";
    let pem_path = dir.path().join("vapid-private.pem");
    std::fs::write(&pem_path, pem).unwrap();

    let result = run_cli(&[
        "tenants",
        "set-push",
        "_default",
        "--platform",
        "webpush",
        "--subject",
        "mailto:ops@example.com",
        "--public-key",
        "BJ-fake-vapid-public-key",
        "--private-key",
        pem_path.to_str().unwrap(),
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["platform"], "webpush");

    // The server credential loader must decrypt what the CLI wrote.
    let store = FrickStore::open(FrickStoreOptions {
        path: db.clone(),
        seed: false,
        idempotency_key_prune_interval_ms: Some(0),
        ..FrickStoreOptions::default()
    })
    .await
    .unwrap();
    let env = FixedCredentialEnv {
        primary: Some(key),
        previous: None,
    };
    let loaded = load_web_push_credentials(store.tenant_settings(), "_default", &env)
        .await
        .expect("decrypt webpush creds");
    assert_eq!(loaded.subject, "mailto:ops@example.com");
    assert_eq!(loaded.public_key, "BJ-fake-vapid-public-key");
    assert_eq!(loaded.private_key, pem);

    #[allow(unsafe_code)]
    unsafe {
        std::env::remove_var("FRICK_PUSH_CRED_KEY");
    }
}

#[tokio::test]
async fn tenants_set_push_webpush_bad_subject() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let pem_path = dir.path().join("bad.pem");
    std::fs::write(&pem_path, "fake").unwrap();
    let result = run_cli(&[
        "tenants",
        "set-push",
        "_default",
        "--platform",
        "webpush",
        "--subject",
        "ops@example.com",
        "--public-key",
        "BJ-fake",
        "--private-key",
        pem_path.to_str().unwrap(),
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 1);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "tenants.setPush.invalidVapidSubject");
}

// ---- inspect ----------------------------------------------------------------

#[tokio::test]
async fn inspect_server_emits_identity() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&[
        "inspect",
        "server",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 0);
    let body = parse_last_json(&result.stdout);
    assert!(body["schemaId"].is_string());
    assert_eq!(body["env"], "development");
}

#[tokio::test]
async fn inspect_jobs_availability() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&["inspect", "jobs", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_last_json(&result.stdout);
    assert!(body["available"].is_boolean());
}

#[tokio::test]
async fn inspect_db_shape() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&["inspect", "db", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 0);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ready"], true);
    assert!(body["applied"].as_u64().unwrap() > 0);
    assert!(body["idempotencyCache"]["capacity"].is_number());
}

#[tokio::test]
async fn inspect_diagnostics_malformed_probe_is_usage() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&[
        "inspect",
        "diagnostics",
        "not-a-valid-probe",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 2);
}

#[tokio::test]
async fn inspect_diagnostics_emits_snapshot() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&[
        "inspect",
        "diagnostics",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_first_json(&result.stdout);
    assert_eq!(body["source"], "cli");
    assert_eq!(body["env"], "development");
    assert!(body["diagnosticsVersion"].is_number());
    assert!(body["schema"]["schemaId"].is_string());
    // A fresh migrated DB is at the foundation revision ⇒ compatible.
    assert_eq!(body["compatibility"]["matched"], true);
    assert!(body["syncTiming"]["snapshotAt"].is_string());
    // `include_capabilities = false` from the CLI ⇒ no capabilities block.
    assert!(body.get("capabilities").is_none());
}

// ---- backup / restore -------------------------------------------------------

#[tokio::test]
async fn backup_to_file_then_restore_round_trip() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;

    // A whole-DB dump to a file.
    let dump = dir.path().join("dump.ndjson");
    let result = run_cli(&[
        "backup",
        "--tenant-id",
        "all",
        "--output",
        dump.to_str().unwrap(),
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["tenantId"], "all");
    assert_eq!(body["output"], dump.to_str().unwrap());
    assert!(body["rows"].as_u64().unwrap() >= 1);

    let written = std::fs::read_to_string(&dump).unwrap();
    assert!(written.ends_with('\n'));
    let first: Value = serde_json::from_str(written.lines().next().unwrap()).unwrap();
    assert_eq!(first["type"], "header");

    // Restore the dump into a fresh, already-migrated DB.
    let dir2 = TempDir::new().unwrap();
    let db2 = db_path(&dir2);
    migrate_up(&db2).await;
    let result = run_cli(&[
        "restore",
        "--input",
        dump.to_str().unwrap(),
        "--confirm",
        "yes",
        "--overwrite",
        "--db-path",
        &db2,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["schemaCompatibility"]["matched"], true);
    assert!(body["rowCounts"].is_object());
    assert!(body["startedAt"].is_string());
    assert!(body["finishedAt"].is_string());
}

#[tokio::test]
async fn backup_stdout_stream_summary_to_stderr() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let result = run_cli(&["backup", "--db-path", &db, "--env", "development"]).await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    // Default tenant scope is `_default` (no --tenant-id given).
    let header: Value = serde_json::from_str(result.stdout.lines().next().unwrap()).unwrap();
    assert_eq!(header["type"], "header");
    // The summary lands on stderr so the NDJSON stream on stdout stays clean.
    let summary = parse_last_json(&result.stderr);
    assert_eq!(summary["ok"], true);
    assert_eq!(summary["tenantId"], "_default");
}

#[tokio::test]
async fn restore_requires_input() {
    let result = run_cli(&["restore", "--confirm", "yes"]).await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.usage");
}

#[tokio::test]
async fn restore_refuses_without_confirm() {
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let dump = dir.path().join("dump.ndjson");
    std::fs::write(&dump, "{}\n").unwrap();
    let result = run_cli(&[
        "restore",
        "--input",
        dump.to_str().unwrap(),
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 3);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.refused");
    assert_eq!(err["error"]["details"]["reason"], "missingConfirmation");
}

#[tokio::test]
async fn restore_store_refusal_is_failure_exit_one() {
    // A dump with no header line is a store-side refusal (`missingHeader`),
    // which the CLI maps to a `cli.restore.<reason>` failure (exit 1) — the
    // deliberate asymmetry vs the missing-confirm refusal (exit 3).
    let dir = TempDir::new().unwrap();
    let db = db_path(&dir);
    migrate_up(&db).await;
    let dump = dir.path().join("dump.ndjson");
    std::fs::write(&dump, "{\"type\":\"objects\",\"row\":{}}\n").unwrap();
    let result = run_cli(&[
        "restore",
        "--input",
        dump.to_str().unwrap(),
        "--confirm",
        "yes",
        "--db-path",
        &db,
        "--env",
        "development",
    ])
    .await;
    assert_eq!(result.exit_code, 1, "{}", result.stdout);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.restore.missingHeader");
}

// ---- lint -------------------------------------------------------------------

#[tokio::test]
async fn lint_clean_exits_zero() {
    let result = run_cli(&["lint"]).await;
    assert_eq!(result.exit_code, 0);
    let summary = parse_last_json(&result.stdout);
    assert_eq!(summary["ok"], true);
    assert_eq!(summary["breaking"], 0);
}

#[tokio::test]
async fn lint_against_drops_object_breaking() {
    let dir = TempDir::new().unwrap();
    let previous_path = dir.path().join("previous.json");
    let previous = serde_json::json!({
        "name": "frick-foundation",
        "schemaId": "frick-foundation",
        "schemaVersion": "0.1.0",
        "schemaRevision": 1,
        "minimumClientRevision": 1,
        "minimumServerRevision": 1,
        "protocol": "frick.realtime",
        "protocolVersion": 1,
        "compatibility": "greenfield-cutover",
        "hash": "frick-foundation-fake",
        "objects": [{
            "id": 9999,
            "name": "DroppedType",
            "fields": [{ "id": 1, "name": "value", "kind": "string", "required": true }],
            "indexes": []
        }],
        "streams": [], "events": [], "presences": [], "signals": [], "blobs": [], "jobs": [], "projections": []
    });
    std::fs::write(&previous_path, serde_json::to_string(&previous).unwrap()).unwrap();
    let result = run_cli(&["lint", "--against", previous_path.to_str().unwrap()]).await;
    assert_eq!(result.exit_code, 1);
    let lines: Vec<&str> = result
        .stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let findings: Vec<Value> = lines[..lines.len() - 1]
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(findings.iter().any(|f| f["ruleId"] == "object.removed"));
    let summary: Value = serde_json::from_str(lines[lines.len() - 1]).unwrap();
    assert_eq!(summary["ok"], false);
    assert!(summary["breaking"].as_u64().unwrap() >= 1);
}

// ---- init / scaffold --------------------------------------------------------

#[tokio::test]
async fn init_creates_file_tree() {
    let dir = TempDir::new().unwrap();
    let app_dir = dir.path().join("app");
    let result = run_cli(&["init", app_dir.to_str().unwrap(), "--no-install"]).await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["install"]["skipped"], true);
    assert_eq!(body["crateDeps"], "git");
    let manifest = std::fs::read_to_string(app_dir.join("Cargo.toml")).unwrap();
    assert!(!manifest.contains("{ path ="));
    assert_eq!(
        manifest
            .matches(&format!("tag = {:?}", env!("CARGO_PKG_VERSION")))
            .count(),
        2
    );
    let package: Value =
        serde_json::from_slice(&std::fs::read(app_dir.join("package.json")).unwrap()).unwrap();
    assert_eq!(
        package["dependencies"]["@fricken/client"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(package["dependencies"].as_object().unwrap().len(), 1);
    let files = [
        "package.json",
        "tsconfig.json",
        "frick.config.json",
        "README.md",
        "src/schema.ts",
        "src/server.ts",
        "tests/smoke.test.ts",
    ];
    for rel in files {
        assert!(app_dir.join(rel).exists(), "missing {rel}");
    }
    let created: Vec<&str> = body["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for rel in files {
        assert!(
            created.iter().any(|p| p.replace('\\', "/").ends_with(rel)),
            "created list missing {rel}"
        );
    }

    // Post-cutover server.ts is data only: no embedded TS server.
    let server = std::fs::read_to_string(app_dir.join("src/server.ts")).unwrap();
    assert!(!server.contains("createFrickServer"));
    assert!(!server.contains("@fricken/server"));
    assert!(!server.contains("app.listen"));
    assert!(server.contains("// frick:projections:imports"));
    assert!(server.contains("// frick:projections:register"));
    assert!(server.contains("export const app = {"));
    assert!(server.contains("schema,"));

    // smoke.test.ts validates the schema instead of booting a server.
    let smoke = std::fs::read_to_string(app_dir.join("tests/smoke.test.ts")).unwrap();
    assert!(smoke.contains("validateSchema"));
    assert!(smoke.contains("@fricken/client/protocol"));
    assert!(smoke.contains("schema.schemaId"));
    assert!(!smoke.contains("createFrickServer"));
    assert!(!smoke.contains("/health"));

    // No scaffolded file may reference the deleted @fricken/server package.
    for rel in files {
        let body = std::fs::read_to_string(app_dir.join(rel)).unwrap();
        assert!(
            !body.contains("@fricken/server"),
            "{rel} still references @fricken/server"
        );
    }
}

#[tokio::test]
async fn init_refuses_existing_file() {
    let dir = TempDir::new().unwrap();
    let app_dir = dir.path().join("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::write(app_dir.join("package.json"), "{}").unwrap();
    let result = run_cli(&["init", app_dir.to_str().unwrap(), "--no-install"]).await;
    assert_eq!(result.exit_code, 3);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.refused");
}

#[tokio::test]
async fn init_emits_mcp_config() {
    let dir = TempDir::new().unwrap();
    let app_dir = dir.path().join("app");
    let result = run_cli(&[
        "init",
        app_dir.to_str().unwrap(),
        "--no-install",
        "--mcp",
        "--port",
        "4111",
    ])
    .await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["mcp"]["endpoint"], "http://127.0.0.1:4111");
    assert_eq!(body["mcp"]["readonly"], true);
    assert_eq!(body["mcp"]["command"], "frick");
    assert_eq!(
        body["mcp"]["args"],
        serde_json::json!(["mcp", "--endpoint", "http://127.0.0.1:4111"])
    );
}

#[tokio::test]
async fn scaffold_object_adds_stub() {
    let dir = TempDir::new().unwrap();
    let app_dir = dir.path().join("app");
    run_cli(&["init", app_dir.to_str().unwrap(), "--no-install"]).await;
    let result = run_cli(&[
        "scaffold",
        "object",
        "Profile",
        "--directory",
        app_dir.to_str().unwrap(),
    ])
    .await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let body = parse_last_json(&result.stdout);
    assert_eq!(body["ok"], true);
    assert_eq!(body["kind"], "object");
    assert_eq!(body["name"], "Profile");
    assert_eq!(body["id"], 2);
    let schema = std::fs::read_to_string(app_dir.join("src/main.rs")).unwrap();
    assert!(schema.contains(".object(\"Profile\", 2,"));
}

#[tokio::test]
async fn scaffold_object_duplicate_refused() {
    let dir = TempDir::new().unwrap();
    let app_dir = dir.path().join("app");
    run_cli(&["init", app_dir.to_str().unwrap(), "--no-install"]).await;
    run_cli(&[
        "scaffold",
        "object",
        "Profile",
        "--directory",
        app_dir.to_str().unwrap(),
    ])
    .await;
    let again = run_cli(&[
        "scaffold",
        "object",
        "Profile",
        "--directory",
        app_dir.to_str().unwrap(),
    ])
    .await;
    assert_eq!(again.exit_code, 3);
    let err = parse_last_json(&again.stderr);
    assert_eq!(err["error"]["code"], "cli.refused");
}

#[tokio::test]
async fn scaffold_projection_creates_file() {
    let dir = TempDir::new().unwrap();
    let app_dir = dir.path().join("app");
    run_cli(&["init", app_dir.to_str().unwrap(), "--no-install"]).await;
    let result = run_cli(&[
        "scaffold",
        "projection",
        "profile-index",
        "--directory",
        app_dir.to_str().unwrap(),
    ])
    .await;
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    assert!(app_dir.join("src/projections/profile-index.ts").exists());
    let server = std::fs::read_to_string(app_dir.join("src/server.ts")).unwrap();
    assert!(server.contains("createProfileIndexProjection"));
}

// ---- unknown command --------------------------------------------------------

#[tokio::test]
async fn unknown_command_exit_two() {
    let result = run_cli(&["nope"]).await;
    assert_eq!(result.exit_code, 2);
    let err = parse_last_json(&result.stderr);
    assert_eq!(err["error"]["code"], "cli.unknown_command");
}

#[test]
fn verify_app_outputs_without_rewriting_them() {
    let tmp = TempDir::new().unwrap();
    let app = tmp.path().join("inventory");
    let run = |dir: &std::path::Path, args: &[&str], code: i32| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_frick"))
            .args(args)
            .current_dir(dir)
            .env("CARGO_NET_OFFLINE", "true")
            .env_remove("FRICK_SCHEMA_PATH")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
        serde_json::from_slice::<Value>(if code == 0 {
            &output.stdout
        } else {
            &output.stderr
        })
        .unwrap()
    };
    run(
        tmp.path(),
        &["init", "inventory", "--crate-deps", "path"],
        0,
    );
    run(tmp.path(), &["context"], 1);
    let nested = app.join("src");
    std::fs::write(
        app.join("frick.config.json"),
        r#"{"token":"PRIVATE_SENTINEL","port":4099}"#,
    )
    .unwrap();
    let info = run(&nested, &["context"], 0);
    assert_eq!(info["exportState"], "missing");
    assert_eq!(run(&nested, &["inspect", "app"], 0), info);
    assert_eq!(info["services"][0]["configuredPort"], 4099);
    assert!(!info.to_string().contains("PRIVATE_SENTINEL"));
    assert!(!app.join("target").exists());
    let missing = run(&app, &["verify"], 1);
    assert_eq!(missing["error"]["details"]["reason"], "missing");
    run(&app, &["verify", "production"], 2);
    let blocked = run(&app, &["verify", "--all"], 1);
    assert_eq!(blocked["error"]["code"], "verify.app");
    assert!(
        blocked["error"]["details"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "localRuntime" && c["status"] == "blocked")
    );
    run(&app, &["schema", "generate"], 0);
    let info = run(&nested, &["context"], 0);
    assert_eq!(info["schema"]["objects"][0]["name"], "Item");
    assert_eq!(
        run(&nested, &["schema", "check"], 0)["schemaId"],
        info["schema"]["id"]
    );
    let success = run(&app.join("src"), &["verify"], 0);
    assert_eq!(success["checked"].as_array().unwrap().len(), 5);
    let incomplete = run(&nested, &["verify", "app"], 1);
    assert!(
        incomplete["error"]["details"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "typescript" && c["status"] == "blocked")
    );
    let binding = app.join("generated/typescript/bindings.ts");
    std::fs::write(&binding, "drift").unwrap();
    let stale = run(&app, &["verify", "generated"], 1);
    assert_eq!(
        stale["error"]["details"]["files"],
        json!(["generated/typescript/bindings.ts"])
    );
    assert_eq!(std::fs::read_to_string(binding).unwrap(), "drift");
    run(&app, &["scaffold", "object", "Warehouse"], 0);
    let changed = run(&app, &["verify"], 1);
    assert_eq!(changed["error"]["details"]["files"][0], "schema.json");
    run(&nested, &["schema", "generate"], 0);
    run(&app, &["verify"], 0);
    std::fs::write(app.join("schema.json"), "PRIVATE_SENTINEL").unwrap();
    assert_eq!(run(&nested, &["context"], 0)["exportState"], "invalid");
}

#[tokio::test]
async fn recovery_is_structured_and_never_replays_secrets_or_confirmation() {
    let secret = "PRIVATE_SENTINEL";
    for (args, resource, destructive, check) in [
        (
            &[
                "mcp",
                "--endpoint",
                "bad://PRIVATE_SENTINEL",
                "--token",
                secret,
            ][..],
            "MCP configuration",
            false,
            "frick mcp --print-config",
        ),
        (
            &["deploy", "image", "--push"],
            "image",
            false,
            "frick deploy image --dry-run",
        ),
        (
            &["migrate", "up", "--env", "production"],
            "migrations",
            true,
            "frick migrate status",
        ),
        (
            &["restore", "--input", secret],
            "database",
            true,
            "frick doctor",
        ),
        (&["reset"], "database", true, "frick doctor"),
    ] {
        let result = run_cli(args).await;
        assert_ne!(result.exit_code, 0);
        assert!(!result.stderr.contains(secret));
        let err = parse_last_json(&result.stderr);
        let recovery = &err["error"]["recovery"];
        assert_eq!(recovery["resource"], resource);
        assert_eq!(recovery["destructive"], destructive);
        assert_eq!(recovery["verify"], check);
        if destructive {
            assert!(recovery["command"].is_null());
        }
    }
}

#[test]
fn validate_before_side_effects() {
    let dir = TempDir::new().unwrap();
    let run = |args: &[&str], code: i32| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_frick"))
            .args(args)
            .current_dir(dir.path())
            .env("FRICK_ENV", "typo")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
        if code != 0 {
            assert!(output.stdout.is_empty());
            assert!(
                serde_json::from_slice::<Value>(&output.stderr).unwrap()["error"]["code"]
                    .is_string()
            );
        }
    };
    run(&["init", "app", "--help"], 0);
    run(&["init", "app", "--install"], 1);
    run(&["init", "app", "--no-instal"], 2);
    run(&["init", "app", "--port"], 2);
    run(&["init", "app", "--port", "1234", "--port", "4321"], 2);
    run(&["reset", "--dev", "--db-path", "db", "--dry-run"], 2);
    run(
        &["reset", "--dev", "--db-path", "db", "--env", "devlopment"],
        2,
    );
    run(&["reset", "--dev", "--db-path", "db"], 2);
    run(&["deploy", "image", "--dry-run", "--tag", "example"], 0);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(app.join("README.md"), "existing").unwrap();
    run(&["init", "app"], 3);
    assert!(!app.join("Cargo.toml").exists());
    std::fs::rename(app.join("README.md"), app.join("original.md")).unwrap();
    run(&["--json", "init", "--no-install", "app"], 0);
    run(&["init", "app", "--install=false"], 3);
    assert!(app.join("Cargo.toml").exists());
    assert_eq!(
        std::fs::read_to_string(app.join("original.md")).unwrap(),
        "existing"
    );
}

#[tokio::test]
async fn capabilities_match_help_dispatch_and_sdk_surfaces() {
    let help = parse_first_json(&run_cli(&["--help"]).await.stdout);
    let record = parse_first_json(&run_cli(&["capabilities"]).await.stdout);
    assert_eq!(record["cliVersion"], env!("CARGO_PKG_VERSION"));
    let contracts = record["commands"].as_array().unwrap();
    for spec in help["commands"].as_array().unwrap() {
        let name = spec["name"].as_str().unwrap();
        assert!(include_str!("../src/lib.rs").contains(&format!(r#""{name}" =>"#)));
        assert!(contracts.iter().any(|c| c["command"] == name));
        for action in spec["subcommands"].as_array().into_iter().flatten() {
            assert!(
                contracts
                    .iter()
                    .any(|c| c["command"] == name && c["action"] == *action)
            );
        }
    }
    for contract in contracts {
        assert!(contract["permissions"].is_array());
        let mut args = vec![contract["command"].as_str().unwrap()];
        if let Some(action) = contract["action"].as_str() {
            args.push(action);
        }
        args.push("--unrecognized");
        assert_eq!(run_cli(&args).await.exit_code, 2);
        if contract["support"] == "previewOnly" {
            assert!(
                contract["flags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["name"] == "dry-run" && f["required"] == true)
            );
        }
    }
    for (sdk, source) in [
        (
            "swift",
            include_str!("../../../packages/swift/Sources/FrickSwift/FrickClient.swift"),
        ),
        (
            "kotlin",
            include_str!(
                "../../../apps/android/frick/src/main/java/dev/frick/client/FrickClient.kt"
            ),
        ),
    ] {
        assert_eq!(record["sdks"][sdk]["sharing"], "client");
        for method in [
            "createInvitation(",
            "acceptInvitation(",
            "listGrants(",
            "revokeGrant(",
        ] {
            assert!(source.contains(method));
        }
    }
    assert_eq!(record["sdks"]["typescript"]["sharing"], "protocolTypes");
    assert!(
        include_str!("../../../packages/protocol/src/sharing.ts")
            .contains("interface FrickInvitation")
    );
}

#[tokio::test]
async fn bundled_examples_cover_all_topics_and_platforms() {
    let index = parse_first_json(&run_cli(&["examples"]).await.stdout);
    for topic in ["auth", "sharing", "offline"] {
        let info = parse_first_json(&run_cli(&["explain", topic]).await.stdout);
        assert!(info["verify"].is_string());
        let all = parse_first_json(&run_cli(&["examples", topic]).await.stdout);
        for sdk in ["typescript", "swift", "kotlin"] {
            let result = parse_first_json(
                &run_cli(&["examples", topic, "--platform", sdk])
                    .await
                    .stdout,
            );
            assert_eq!(result["version"], index["version"]);
            assert!(result["code"].is_string());
            assert_eq!(result["code"], all["examples"][sdk]);
        }
    }
    assert_eq!(
        run_cli(&["examples", "auth", "--platform", "unknown"])
            .await
            .exit_code,
        2
    );
    assert_eq!(run_cli(&["explain", "unknown"]).await.exit_code, 2);
}

#[test]
fn agent_refresh_preserves_custom_guidance_and_refuses_conflicts() {
    let temp = TempDir::new().unwrap();
    let app = temp.path().join("demo");
    let run = |cwd: &std::path::Path, args: &[&str], status: i32| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_frick"))
            .current_dir(cwd)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{output:?}");
    };
    run(temp.path(), &["init", "demo", "--agents", "other"], 2);
    assert!(!app.exists());
    run(temp.path(), &["init", "demo", "--agents", "all"], 0);
    for file in [
        "CLAUDE.md",
        ".cursorrules",
        ".frick/project.json",
        ".frick/environments.json",
        ".frick/recipes.json",
        ".frick/decisions.md",
    ] {
        assert!(app.join(file).is_file());
    }
    let path = app.join("AGENTS.md");
    let custom = format!(
        "My rules\n{}More rules\n",
        std::fs::read_to_string(&path).unwrap()
    );
    std::fs::write(&path, &custom).unwrap();
    std::fs::rename(app.join("package.json"), app.join("package.saved")).unwrap();
    let refresh = ["agents", "refresh"];
    run(&app.join("src"), &refresh, 0);
    let updated = std::fs::read_to_string(&path).unwrap();
    assert!(
        updated.starts_with("My rules\n")
            && updated.ends_with("More rules\n")
            && updated.contains("no TypeScript")
    );
    run(&app, &refresh, 0);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), updated);
    let changed = updated.replace("frick context", "my command");
    std::fs::write(&path, &changed).unwrap();
    run(&app, &refresh, 3);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), changed);
}

#[tokio::test]
async fn starter_validates_before_writing_and_separates_development_from_deploy() {
    let tmp = TempDir::new().unwrap();
    let app = tmp.path().join("demo");
    let dir = app.to_str().unwrap();
    for invalid in [
        &["--clients", "typescript", "--no-typescript"][..],
        &["--features", "items,unknown"],
        &["--storage", "bad"],
        &["--auth", "invalid"],
        &["--port", "0", "--features", "items,mcp"],
    ] {
        let args = [&["init", dir][..], invalid].concat();
        assert_eq!(run_cli(&args).await.exit_code, 2);
        assert!(!app.exists());
    }
    let result = run_cli(&[
        "init",
        dir,
        "--storage",
        "postgres",
        "--auth",
        "demo",
        "--clients",
        "none",
        "--features",
        "items,mcp",
    ])
    .await;
    assert_eq!(result.exit_code, 0);
    let summary = parse_first_json(&result.stdout);
    assert!(summary["mcp"].is_object());
    assert_eq!(summary["starter"]["clients"], json!([]));
    assert!(!app.join("package.json").exists());
    let deploy =
        parse_first_json(&std::fs::read_to_string(app.join(".frick/deploy.json")).unwrap());
    assert_eq!(deploy["environment"]["FRICK_DEMO_AUTH_ENABLED"], "false");
    assert_eq!(deploy["environment"]["FRICK_DB_DRIVER"], "postgres");
    assert!(
        deploy["requiredInputs"]
            .as_array()
            .unwrap()
            .contains(&json!("FRICK_DATABASE_URL"))
    );
    assert!(!app.join(".frick/local").exists());
    assert!(
        std::fs::read_to_string(app.join(".gitignore"))
            .unwrap()
            .contains("/.frick/local/")
    );
}

#[tokio::test]
async fn react_starter_has_matching_dependencies_and_browser_check() {
    let tmp = TempDir::new().unwrap();
    let app = tmp.path().join("webapp");
    let result = run_cli(&["init", app.to_str().unwrap(), "--clients", "react"]).await;
    assert_eq!(result.exit_code, 0);
    let package: Value =
        serde_json::from_slice(&std::fs::read(app.join("package.json")).unwrap()).unwrap();
    assert_eq!(
        package["dependencies"]["@fricken/client"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        package["scripts"]["test"]
            .as_str()
            .unwrap()
            .ends_with("vitest run --root . --dir tests")
    );
    for file in [
        "web/index.html",
        "web/main.tsx",
        "web/style.css",
        "tests/browser.mjs",
        "vite.config.mjs",
    ] {
        assert!(app.join(file).is_file());
    }
}

#[tokio::test]
async fn swiftui_starter_wires_app_schema_and_port() {
    let tmp = TempDir::new().unwrap();
    let app = tmp.path().join("inventory");
    let result = run_cli(&[
        "init",
        app.to_str().unwrap(),
        "--clients",
        "swiftui",
        "--port",
        "45700",
    ])
    .await;
    assert_eq!(result.exit_code, 0);
    assert!(!app.join("package.json").exists());
    for file in [
        "ios/Sources/SharedList.swift",
        "ios/UITests/SharedListTests.swift",
    ] {
        let text = std::fs::read_to_string(app.join(file)).unwrap();
        assert!(text.contains("127.0.0.1:45700"));
    }
    let project = std::fs::read_to_string(app.join("ios/project.yml")).unwrap();
    assert!(project.contains("../generated/swift"));
    assert_eq!(
        project
            .matches("https://github.com/briannadoubt/Frick.git")
            .count(),
        1
    );
    assert!(project.contains(&format!("exactVersion: \"{}\"", env!("CARGO_PKG_VERSION"))));
    assert!(project.contains("product: FrickSwift"));
}

#[tokio::test]
async fn multi_client_starter_produces_one_app_and_distinct_android_bindings() {
    let tmp = TempDir::new().unwrap();
    let app = tmp.path().join("inventory");
    let dir = app.to_str().unwrap();
    for invalid in ["none,android", "react,typescript", "swiftui,swiftui"] {
        assert_eq!(
            run_cli(&["init", dir, "--clients", invalid])
                .await
                .exit_code,
            2
        );
        assert!(!app.exists());
    }
    let result = run_cli(&["init", dir, "--clients", "android,react,swiftui"]).await;
    assert_eq!(result.exit_code, 0);
    for file in [
        "android/build.gradle.kts",
        "ios/project.yml",
        "web/main.tsx",
        "android/src/main/kotlin/MainActivity.kt",
    ] {
        assert!(app.join(file).is_file());
    }
    assert!(
        std::fs::read_to_string(app.join("src/main.rs"))
            .unwrap()
            .contains("package dev.frick.starter.generated")
    );
}

#[tokio::test]
async fn version_flags_are_standalone() {
    for flag in ["--version", "-V"] {
        let result = run_cli(&[flag]).await;
        assert_eq!(result.exit_code, 0);
        assert_eq!(
            result.stdout,
            concat!("frick ", env!("CARGO_PKG_VERSION"), "\n")
        );
        assert!(result.stderr.is_empty());
    }
    assert_ne!(run_cli(&["help", "--version"]).await.exit_code, 0);
}

#[cfg(unix)]
#[test]
fn init_checks_prerequisites_without_writes_or_tool_execution() {
    use std::{net::TcpListener, os::unix::fs::symlink, process::Command};
    let temp = TempDir::new().unwrap();
    let app = temp.path().join("inventory");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_frick"))
            .current_dir(temp.path())
            .env_clear()
            .env("PATH", temp.path())
            .args(["init", "inventory", "--check"])
            .args(args)
            .output()
            .unwrap()
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let failure = run(&[
        "--port",
        &port,
        "--storage",
        "postgres",
        "--clients",
        "react",
    ]);
    assert_eq!(failure.status.code(), Some(1));
    let err: Value = serde_json::from_slice(&failure.stderr).unwrap();
    assert_eq!(err["error"]["code"], "init.prerequisites");
    let details = &err["error"]["details"];
    assert_eq!(details["portAvailable"], false);
    assert_eq!(
        details["missingTools"],
        json!(["cargo", "python3", "frick-server", "node", "pnpm", "docker"])
    );
    assert!(!app.exists());
    for name in ["cargo", "python3", "frick-server"] {
        symlink(
            if std::path::Path::new("/usr/bin/false").exists() {
                "/usr/bin/false"
            } else {
                "/bin/false"
            },
            temp.path().join(name),
        )
        .unwrap();
    }
    let result = run(&["--clients", "none", "--port", "0"]);
    assert!(result.status.success(), "{result:?}");
    let record: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(record["filesWritten"], false);
    assert!(!app.exists());
    std::fs::write(&app, "existing").unwrap();
    assert_eq!(run(&[]).status.code(), Some(3));
    assert_eq!(std::fs::read_to_string(app).unwrap(), "existing");
}
