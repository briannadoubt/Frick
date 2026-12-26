//! Public CLI failure contracts in a disposable directory with no inherited secrets.
use serde_json::Value;
use std::{net::TcpListener, process::Command};
use tempfile::TempDir;

fn failure(root: &TempDir, args: &[&str], exit: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_frick"))
        .current_dir(root.path())
        .env_clear()
        .env("PATH", root.path())
        .env("FRICK_SCHEMA_PATH", root.path().join("schema.json"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
    assert!(output.stdout.is_empty());
    let record: Value = serde_json::from_slice(&output.stderr).unwrap();
    record["error"].clone()
}

#[test]
fn common_failures_have_stable_recovery_fields() {
    let temp = TempDir::new().unwrap();
    std::fs::write(temp.path().join("schema.json"), "{invalid schema bytes").unwrap();
    for (args, exit, code, cause, field, verify) in [
        (
            &["init", "demo", "--port", "invalid"][..],
            2,
            "cli.usage",
            "invalid_input",
            "arguments",
            "frick help",
        ),
        (
            &["init", "demo", "--check", "--port", "0"],
            1,
            "init.prerequisites",
            "starter_prerequisites",
            "details.fixes",
            "frick doctor",
        ),
        (
            &["schema", "check"],
            1,
            "schema.invalid",
            "invalid_schema",
            "schema",
            "frick schema check",
        ),
        (
            &["migrate", "up", "--env", "production"],
            3,
            "cli.refused",
            "migration_refused",
            "environment",
            "frick migrate status",
        ),
        (
            &["migrate", "status", "--db-path", "schema.json"],
            1,
            "cli.store",
            "storage_failure",
            "database",
            "frick migrate status",
        ),
    ] {
        let error = failure(&temp, args, exit);
        assert_eq!(error["code"], code);
        let recovery = &error["recovery"];
        assert_eq!(recovery["cause"], cause);
        assert_eq!(recovery["field"], field);
        assert_eq!(recovery["verify"], verify);
        assert!(recovery["instruction"].is_string());
        assert!(!recovery.to_string().contains(temp.path().to_str().unwrap()));
        let mut pretty = args.to_vec();
        pretty.push("--pretty");
        assert_eq!(failure(&temp, &pretty, exit), error);
    }
    assert!(!temp.path().join("demo").exists());
    assert!(!temp.path().join("frick.sqlite").exists());
}

#[test]
fn busy_port_and_missing_tools_are_both_actionable() {
    let temp = TempDir::new().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let error = failure(
        &temp,
        &["init", "demo", "--check", "--port", &port.to_string()],
        1,
    );
    assert_eq!(error["code"], "init.prerequisites");
    let details = &error["details"];
    assert_eq!(details["portAvailable"], false);
    assert_eq!(details["port"], port);
    assert!(
        details["missingTools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "cargo")
    );
    assert!(
        details["fixes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str().unwrap().contains("FRICK_PORT=0"))
    );
    assert!(!temp.path().join("demo").exists());
}
