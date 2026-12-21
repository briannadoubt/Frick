//! Exercise real process stdio. In-memory CLI tests cannot detect a held stdout lock.
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn stdio_serves_filtered_tools_without_holding_stdout() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_frick"))
        .args(["mcp", "--allow-writes"])
        .env(
            "FRICK_MCP_OBJECT_PERMISSIONS",
            r#"{"Note":["read","create"]}"#,
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("frick mcp did not finish after stdin closed");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let tools = reply["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "frick_create_object"));
    assert!(!tools.iter().any(|t| t["name"] == "frick_delete_object"));
}
