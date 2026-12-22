//! The `frick` CLI binary (FR-252). Thin wrapper: parse argv, drive
//! [`frick_cli::run`], map the returned exit code onto `process::exit`.

use std::io::{self, Write};

#[tokio::main]
async fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // MCP writes from Tokio's blocking pool. A lock held across run()
    // would prevent that thread from flushing even the first response.
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let code = frick_cli::run_binary(&argv, &mut stdout, &mut stderr).await;
    let _ = stdout.flush();
    let _ = stderr.flush();
    std::process::exit(code);
}
