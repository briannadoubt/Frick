use frick_protocol::{FrickSchema, foundation_schema};
use frick_store::packed::encode_packed;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn inspect(root: &Path, tenant: &str, user: &str, limit: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_frick"))
        .env_clear()
        .current_dir(root)
        .args([
            "inspect",
            "local",
            "--tenant-id",
            tenant,
            "--user-id",
            user,
            "--limit",
            limit,
        ])
        .output()
        .unwrap()
}

#[test]
fn inspect_is_scoped_bounded_and_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join(".frick/local");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/main.rs"), "// frick:schema:start").unwrap();
    fs::write(root.join("Cargo.toml"), "").unwrap();
    fs::write(root.join(".frick/starter.json"), r#"{"storage":"sqlite"}"#).unwrap();
    let mut schema = json!(foundation_schema());
    schema["objects"] = json!([{"id":1,"name":"Note","indexes":[],"fields":[
        {"id":1,"name":"title","kind":"string","required":true},
        {"id":2,"name":"ownerUserId","kind":"string","required":true}
    ]}]);
    fs::write(root.join("schema.json"), schema.to_string()).unwrap();
    let db = dir.join("app.sqlite");
    assert!(!inspect(root, "a", "guest", "3").status.success());
    assert!(!db.exists());
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("PRAGMA journal_mode=WAL;
        CREATE TABLE schema_versions(manifest BLOB,created_at TEXT);
        CREATE TABLE objects(tenant_id,app_id,object_type,object_id,version,packed BLOB);
        CREATE TABLE grants(tenant_id,record_type,record_id,owner_user_id,grantee_user_id,permission,revoked_at);
        INSERT INTO grants VALUES ('a','Note','private1','owner','guest','read',NULL),('a','Note','private2','owner','guest','write','yesterday'),('b','Note','private2','owner','guest','write',NULL);
    ").unwrap();
    let manifest: FrickSchema = serde_json::from_value(schema.clone()).unwrap();
    conn.execute(
        "INSERT INTO schema_versions VALUES (?1,'now')",
        [encode_packed(&manifest).unwrap()],
    )
    .unwrap();
    for (tenant, app, id) in [
        ("a", "_default", "private1"),
        ("a", "_default", "private2"),
        ("a", "other", "private3"),
        ("b", "_default", "private4"),
    ] {
        let packed = encode_packed(&(1, id, vec![(1, "secret-title"), (2, "owner")])).unwrap();
        conn.execute(
            "INSERT INTO objects VALUES (?1,?2,'Note',?3,1,?4)",
            params![tenant, app, id, packed],
        )
        .unwrap();
    }
    fs::write(dir.join("subscriptions.json"),json!({"observedAtMs":100,"schemaHash":schema["hash"],"tenantId":"a","appId":"_default","userId":"guest","objects":["Note","secret-type"],"password":"secret"}).to_string()).unwrap();
    let capture = || {
        ["app.sqlite", "app.sqlite-wal", "app.sqlite-shm"].map(|f| fs::read(dir.join(f)).unwrap())
    };
    let before = capture();
    let read = |user, limit| {
        let output = inspect(root, "a", user, limit);
        assert!(output.status.success(), "{output:?}");
        let s = String::from_utf8(output.stdout).unwrap();
        assert!(!s.contains("secret") && !s.contains("private"));
        serde_json::from_str::<Value>(&s).unwrap()
    };
    let guest = read("guest", "50");
    assert_eq!(guest["records"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(guest["records"]["items"][0]["permission"], "read");
    assert_eq!(guest["subscriptions"]["objects"], json!(["Note"]));
    let owner = read("owner", "1");
    assert_eq!(owner["subscriptions"]["source"], "unavailable");
    assert_eq!(owner["records"]["truncated"], true);
    assert_eq!(
        read("owner", "50")["records"]["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(read("stranger", "50")["records"]["items"], json!([]));
    assert!(!inspect(root, "a", "owner", "51").status.success());
    assert_mcp_inspection(root, &read("guest", "20"));
    assert_eq!(before, capture());
}

fn assert_mcp_inspection(root: &Path, guest: &Value) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_frick"))
        .current_dir(root)
        .env_clear()
        .args(["mcp", "--project", "--readonly"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for (id, name, args) in [
        (
            1,
            "frick_inspect_local",
            json!({"tenantId":"a","userId":"guest"}),
        ),
        (2, "frick_migrate_up", json!({})),
        (
            3,
            "frick_inspect_local",
            json!({"tenantId":"a","userId":"--db-path"}),
        ),
        (
            4,
            "frick_inspect_local",
            json!({"tenantId":"absent","userId":"guest"}),
        ),
    ] {
        let request = json!({"id":id,"jsonrpc":"2.0","method":"tools/call","params":{"name":name,"arguments":args}});
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains("secret") && !text.contains("private"));
    let results: Vec<_> = text
        .lines()
        .map(|line| {
            serde_json::from_str::<Value>(line).unwrap()["result"]["structuredContent"].clone()
        })
        .collect();
    assert_eq!(&results[0], guest);
    assert_eq!(results[1]["code"], "project.denied");
    assert_eq!(results[2]["code"], "project.invalid");
    assert_eq!(results[3]["records"]["items"], json!([]));
}
