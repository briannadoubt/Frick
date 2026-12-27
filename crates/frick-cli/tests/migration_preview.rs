use frick_protocol::foundation_schema;
use serde_json::{Value, json};
use std::{
    fs,
    process::{Command, Output},
};

fn original() -> Value {
    let mut schema = json!(foundation_schema());
    schema["objects"] = json!([{"id":1,"name":"Item","indexes":[],"fields":[
        {"id":1,"name":"title","kind":"string","required":true},
        {"id":2,"name":"count","kind":"int","required":false}
    ]}]);
    schema
}

fn execute(candidate: &Value) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let before = serde_json::to_vec(&original()).unwrap();
    let after = serde_json::to_vec(candidate).unwrap();
    fs::write(dir.path().join("before.json"), &before).unwrap();
    fs::write(dir.path().join("after.json"), &after).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_frick"))
        .current_dir(dir.path())
        .env_clear()
        .env("FRICK_DB_PATH", dir.path().join("unexpected/db.sqlite"))
        .args([
            "migrate",
            "preview",
            "--against",
            "before.json",
            "--candidate",
            "after.json",
        ])
        .output()
        .unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert_eq!(fs::read(dir.path().join("before.json")).unwrap(), before);
    assert_eq!(fs::read(dir.path().join("after.json")).unwrap(), after);
    result
}

fn preview(candidate: &Value) -> Value {
    let output = execute(candidate);
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn previews_additions_and_binds_every_field_to_the_digest() {
    let mut schema = original();
    assert_eq!(preview(&schema)["risk"], "unchanged");
    schema["hash"] = json!("item-v2");
    schema["schemaRevision"] = json!(2);
    schema["objects"][0]["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":3,"name":"aisle","kind":"string","required":false}));
    let plan = preview(&schema);
    assert_eq!(plan, preview(&schema));
    assert_eq!(plan["risk"], "additive");
    assert_eq!(plan["affectedObjects"][0]["added"][0]["name"], "aisle");
    assert_eq!(plan["previousClient"]["compatible"], true);
    schema["objects"][0]["fields"][2]["required"] = json!(true);
    let required = preview(&schema);
    assert_ne!(required["planDigest"], plan["planDigest"]);
    assert_eq!(required["risk"], "breaking");
    assert_eq!(required["backfillRequired"], true);
}

#[test]
fn reports_removals_changed_types_and_both_revision_floors() {
    let mut schema = original();
    schema["schemaRevision"] = json!(2);
    schema["minimumClientRevision"] = json!(2);
    schema["minimumServerRevision"] = json!(2);
    schema["objects"][0]["fields"] = json!([{"id":1,"name":"title","kind":"int","required":true}]);
    let plan = preview(&schema);
    assert_eq!(plan["previousClient"]["reason"], "clientTooOld");
    assert_eq!(plan["candidateClient"]["reason"], "serverTooOld");
    assert_eq!(plan["potentialDataLoss"], true);
    assert_eq!(plan["identityReused"], true);
    let obj = &plan["affectedObjects"][0];
    assert_eq!(obj["removed"][0]["name"], "count");
    assert_eq!(obj["changed"][0]["before"]["kind"], "string");
    assert_eq!(obj["changed"][0]["after"]["kind"], "int");
    schema["objects"] = json!([]);
    let deleted = preview(&schema);
    assert_eq!(deleted["affectedObjects"][0]["before"], "Item");
    assert_eq!(deleted["potentialDataLoss"], true);
}

#[test]
fn rejects_invalid_snapshots_without_echoing_contents() {
    let mut schema = original();
    schema["protocol"] = json!("do-not-echo");
    let output = execute(&schema);
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("do-not-echo"));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "migrate.snapshot");
}
