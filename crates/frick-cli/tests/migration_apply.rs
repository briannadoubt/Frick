use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cli(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_frick"))
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .args(args)
        .output()
        .unwrap()
}
fn preview(root: &Path) -> String {
    let output = cli(
        root,
        &[
            "migrate",
            "preview",
            "--against",
            "schema.json",
            "--candidate",
            "next.json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    plan["planDigest"].as_str().unwrap().to_owned()
}

#[test]
fn apply_checks_snapshot_and_generated_source_before_replacing_bindings() {
    let dir = tempfile::tempdir().unwrap();
    let init = cli(
        dir.path(),
        &["init", "fixture", "--crate-deps", "path", "--no-typescript"],
    );
    assert!(init.status.success(), "{init:?}");
    let root = &dir.path().join("fixture");
    let built = Command::new("cargo")
        .current_dir(root)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let initial = fs::read(root.join("schema.json")).unwrap();
    let mut schema: Value = serde_json::from_slice(&initial).unwrap();
    schema["schemaRevision"] = json!(2);
    schema["hash"] = json!("fixture-next");
    let write = |next: &Value| {
        fs::write(root.join("next.json"), serde_json::to_vec(next).unwrap()).unwrap();
    };
    let mut removal = schema.clone();
    removal["objects"] = json!([]);
    write(&removal);
    let destructive = preview(root);
    let apply = |digest: &str, acknowledge: bool| {
        let mut args = vec![
            "migrate",
            "apply",
            "--candidate",
            "next.json",
            "--confirm",
            digest,
        ];
        if acknowledge {
            args.push("--allow-data-loss");
        }
        cli(root, &args)
    };
    assert!(
        String::from_utf8_lossy(&apply(&destructive, false).stderr).contains("--allow-data-loss")
    );
    assert!(
        String::from_utf8_lossy(&apply(&destructive, true).stderr).contains("separate migration")
    );
    schema["objects"][0]["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":4,"name":"aisle","kind":"string","required":false}));
    write(&schema);
    assert_eq!(apply(&destructive, false).status.code(), Some(3));
    assert_eq!(fs::read(root.join("schema.json")).unwrap(), initial);
    let plan = preview(root);
    let main = root.join("src/main.rs");
    let source = fs::read_to_string(&main)
        .unwrap()
        .replace(".revision(1)", ".revision(2)")
        .replace(".hash(hash)", ".hash(\"fixture-next\")")
        .replace(
            ".index(\"byTitle\"",
            ".field(field::string(\"aisle\", 4)).index(\"byTitle\"",
        );
    fs::write(&main, source).unwrap();
    let result = apply(&plan, false);
    assert!(result.status.success(), "{result:?}");
    for output in [
        "schema.json",
        "generated/swift/FrickGenerated.swift",
        "generated/kotlin/FrickGenerated.kt",
        "generated/typescript/bindings.ts",
    ] {
        assert!(
            fs::read_to_string(root.join(output))
                .unwrap()
                .contains("aisle"),
            "{output}"
        );
    }
    assert_eq!(apply(&plan, false).status.code(), Some(3));
}
