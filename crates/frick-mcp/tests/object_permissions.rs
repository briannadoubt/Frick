use frick_mcp::{
    FrickMcpOptions, FrickMcpServer, ObjectPermissions, PERMISSIONS_ENV,
    http::{HttpResponse, MockRecordingHttp},
};
use serde_json::{Value, json};
use std::sync::Arc;

const RULES: &str = r#"{"Note":["read","update"],"Task":["create"],"Draft":["delete"]}"#;

async fn invoke(server: &FrickMcpServer, method: &str, params: Value) -> Value {
    server
        .handle(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
        .await
        .unwrap()["result"]
        .clone()
}

fn bridge(raw: &str, writes: bool) -> (FrickMcpServer, Arc<MockRecordingHttp>) {
    let http = Arc::new(MockRecordingHttp::with_response(HttpResponse {
        status: 200,
        text: r#"{"ok":true}"#.into(),
    }));
    let options = FrickMcpOptions {
        token: Some("private-session".into()),
        object_permissions: Some(ObjectPermissions::parse(raw).unwrap()),
        allow_writes: writes,
        ..Default::default()
    };
    (FrickMcpServer::new(&options, http.clone()), http)
}

#[tokio::test]
async fn discovery_and_direct_calls_apply_the_same_grants() {
    let (server, http) = bridge(RULES, true);
    let discovery = invoke(&server, "tools/list", json!({})).await;
    let tools = discovery["tools"].as_array().unwrap();
    for (name, allowed) in [
        ("frick_read_object", "Note"),
        ("frick_list_objects", "Note"),
        ("frick_update_object", "Note"),
        ("frick_create_object", "Task"),
        ("frick_delete_object", "Draft"),
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(
            tool["inputSchema"]["properties"]["type"]["enum"],
            json!([allowed])
        );
        for kind in ["Note", "Task", "Draft", "note", "Unknown"] {
            let before = http.calls().len();
            let result = invoke(
                &server,
                "tools/call",
                json!({"name":name,"arguments":{
                    "type":kind,"id":"x","expectedVersion":1,"fields":{"body":"value"}
                }}),
            )
            .await;
            assert_eq!(result["isError"], kind != allowed, "{name} {kind} {result}");
            assert_eq!(http.calls().len(), before + usize::from(kind == allowed));
            if kind != allowed {
                assert_eq!(result["structuredContent"]["status"], 403);
            }
        }
    }
    let config = invoke(&server, "tools/call", json!({"name":"frick_mcp_config"})).await;
    assert!(!config.to_string().contains("private-session"));
    let raw = config["structuredContent"]["env"][PERMISSIONS_ENV]
        .as_str()
        .unwrap();
    assert_eq!(
        ObjectPermissions::parse(raw),
        ObjectPermissions::parse(RULES)
    );
}

#[tokio::test]
async fn empty_policy_and_global_readonly_can_only_remove_access() {
    for (policy, writes) in [("{}", true), (RULES, false)] {
        let (server, http) = bridge(policy, writes);
        let discovery = invoke(&server, "tools/list", json!({})).await.to_string();
        assert_eq!(discovery.contains("frick_read_object"), !writes);
        assert_eq!(discovery.contains("frick_append_event"), writes);
        assert!(!discovery.contains("frick_update_object"));
        let denied = invoke(
            &server,
            "tools/call",
            json!({"name":"frick_update_object","arguments":{
                "type":"Note","id":"n","expectedVersion":1,"fields":{"body":"x"}
            }}),
        )
        .await;
        assert_eq!(denied["isError"], true);
        assert!(http.calls().is_empty());
    }
}
