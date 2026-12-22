//! Opt-in, workspace-bound development tools. No runtime operations are inherited.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

struct Project {
    root: PathBuf,
    scratch: tempfile::TempDir,
    writes: bool,
    dev: bool,
    recovery: [bool; 2],
    journal: Option<fs::File>,
    release: Option<LocalRelease>,
    audit: std::collections::VecDeque<Value>,
    session: Option<Session>,
}

struct LocalRelease {
    plan: PathBuf,
    id: String,
    context: String,
    apply: bool,
    snapshot: bool,
}

impl LocalRelease {
    fn load(
        parsed: &ParsedArgs,
        root: &std::path::Path,
        scratch: &std::path::Path,
    ) -> Result<Option<Self>, CliError> {
        let apply = parsed.flag_bool_present("allow-local-apply");
        let snapshot = parsed.flag_bool_present("allow-local-snapshot");
        if !(apply || snapshot) || parsed.flag_bool_present("readonly") {
            return Ok(None);
        }
        let bad = || {
            CliError::refused(
                "Local operations require --audit-file and --local-plan for a dedicated local Docker context",
            )
        };
        let plan: Value = parsed
            .flag_str("local-plan")
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(bad)?;
        let inputs = &plan["inputs"];
        let context = inputs["target"].as_str().ok_or_else(bad)?;
        if parsed.flag_str("audit-file").is_none()
            || inputs["environment"] != "local"
            || context == "default"
            || std::env::var("DOCKER_CONTEXT").as_deref() != Ok(context)
            || super::release_plan::plan(root, inputs)? != plan
        {
            return Err(bad());
        }
        let path = scratch.join("approved.json");
        fs::write(&path, plan.to_string()).map_err(|_| bad())?;
        Ok(Some(Self {
            plan: path,
            id: plan["planId"].as_str().ok_or_else(bad)?.to_owned(),
            context: context.to_owned(),
            apply,
            snapshot,
        }))
    }
    fn local(&self) -> bool {
        std::env::var_os("DOCKER_HOST").is_none()
            && Command::new("docker")
                .args([
                    "context",
                    "inspect",
                    &self.context,
                    "--format",
                    "{{.Endpoints.docker.Host}}",
                ])
                .output()
                .is_ok_and(|o| o.status.success() && o.stdout.starts_with(b"unix:///"))
    }
}

impl Project {
    fn journal(&mut self, op: &str, status: &str) -> bool {
        use std::io::Write;
        let Some(file) = self.journal.as_mut() else {
            return true;
        };
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let event = json!({"atMs":at,"operation":op,"status":status,"planId":self.release.as_ref().map(|r|&r.id)});
        writeln!(file, "{event}")
            .and_then(|()| file.sync_data())
            .is_ok()
    }
    fn release_action(&mut self, name: &str, args: &Value) -> Result<Value, &'static str> {
        let approved = self.release.as_mut().ok_or("project.denied")?;
        if args["planId"] != approved.id || !approved.local() {
            return Err("project.denied");
        }
        let action = if name == "frick_local_apply" {
            approved.apply = false;
            "apply"
        } else {
            approved.snapshot = false;
            "snapshot"
        };
        let path = approved.plan.clone();
        let id = approved.id.clone();
        let result = self.cli(&[
            "deploy",
            action,
            "--plan",
            path.to_str().ok_or("project.io")?,
            "--confirm",
            &id,
        ])?;
        if result["ok"] != true {
            return Err("release.failed");
        }
        Ok(json!({"ok":true,"planId":id,"action":action,"backupSha256":result["backupSha256"]}))
    }
}

impl Project {
    fn permitted(&self, name: &str, read: bool) -> bool {
        match name {
            "frick_local_apply" => self.release.as_ref().is_some_and(|r| r.apply),
            "frick_local_snapshot" => self.release.as_ref().is_some_and(|r| r.snapshot),
            "frick_dev_backup" => self.dev && self.recovery[0],
            "frick_dev_restore" => self.dev && self.recovery[1],
            n if n.starts_with("frick_dev_") => self.dev,
            _ => read || self.writes,
        }
    }

    fn tools(&self) -> Vec<Value> {
        let mut tools = vec![];
        for (name, description, required) in [
            (
                "frick_local_apply",
                "Apply one operator-pinned loopback deployment",
                vec!["planId"],
            ),
            (
                "frick_local_snapshot",
                "Snapshot one operator-pinned loopback deployment",
                vec!["planId"],
            ),
            (
                "frick_dev_status",
                "Read sandbox health, counters and recent redacted events",
                vec![],
            ),
            ("frick_context", "Read current project metadata", vec![]),
            (
                "frick_inspect_local",
                "Inspect local SQLite record metadata and subscription evidence",
                vec!["tenantId", "userId"],
            ),
            (
                "frick_incident",
                "Analyze an inline diagnostic report",
                vec!["report", "tenantId", "traceId"],
            ),
            ("frick_capabilities", "Read CLI contracts", vec![]),
            ("frick_schema", "Read the current schema", vec![]),
            (
                "frick_change_plan",
                "Compile and preview a structured change",
                vec!["change"],
            ),
            (
                "frick_change_apply",
                "Apply an approved change",
                vec!["change", "planId"],
            ),
            ("frick_generate", "Run the trusted app generator", vec![]),
            (
                "frick_migrate_status",
                "Inspect disposable SQLite migrations",
                vec![],
            ),
            ("frick_migrate_up", "Migrate disposable SQLite", vec![]),
            (
                "frick_dev_start",
                "Start a loopback SQLite sandbox and seed two accounts",
                vec![],
            ),
            (
                "frick_dev_backup",
                "Snapshot the session SQLite store",
                vec![],
            ),
            (
                "frick_dev_restore",
                "Replace session SQLite data with the confirmed snapshot",
                vec!["snapshotId"],
            ),
            (
                "frick_activity",
                "Read recent project tool outcomes",
                vec![],
            ),
            ("frick_dev_stop", "Stop the session-owned server", vec![]),
            (
                "frick_dev_check",
                "Check readiness and trace anonymous access",
                vec![],
            ),
        ] {
            let read = matches!(
                name,
                "frick_activity"
                    | "frick_dev_status"
                    | "frick_context"
                    | "frick_capabilities"
                    | "frick_schema"
                    | "frick_incident"
                    | "frick_inspect_local"
            );
            if !self.permitted(name, read) {
                continue;
            }
            let mut properties = json!({});
            for &k in &required {
                properties[k] =
                    json!({"type":if k=="change" || k=="report"{"object"}else{"string"}});
            }
            tools.push(json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},"annotations":{"readOnlyHint":read}}));
        }
        tools
    }

    fn cli(&self, args: &[&str]) -> Result<Value, &'static str> {
        let mut cmd = Command::new(std::env::current_exe().map_err(|_| "project.io")?);
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().starts_with("FRICK_") {
                cmd.env_remove(k);
            }
        }
        if args.starts_with(&["deploy", "apply"]) {
            cmd.env(
                "FRICK_ADMIN_TOKEN",
                std::env::var_os("FRICK_ADMIN_TOKEN").ok_or("release.credentials")?,
            );
        }
        let output = cmd
            .current_dir(&self.root)
            .env(
                "FRICK_ENV",
                if args[0] == "context" {
                    std::env::var("FRICK_ENV").unwrap_or_else(|_| "development".into())
                } else {
                    "test".to_owned()
                },
            )
            .stdin(Stdio::null())
            .args(args)
            .output()
            .map_err(|_| "project.io")?;
        if output.status.success() {
            serde_json::from_slice(&output.stdout).map_err(|_| "project.output")
        } else {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap_or_default();
            Ok(
                json!({"ok":false,"code":error["error"]["code"],"recovery":error["error"]["recovery"]}),
            )
        }
    }

    fn dev_action(&mut self, name: &str, args: &Value) -> Result<Value, &'static str> {
        match name {
            "frick_dev_status" => self
                .session
                .as_mut()
                .ok_or("dev.disconnected")?
                .command("status"),
            "frick_dev_backup" => self
                .session
                .as_mut()
                .ok_or("dev.disconnected")?
                .command("backup"),
            "frick_dev_restore" => {
                let id = args["snapshotId"]
                    .as_str()
                    .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or("project.invalid")?;
                self.session
                    .as_mut()
                    .ok_or("dev.disconnected")?
                    .command(&format!("restore {id}"))
            }
            "frick_dev_start" => {
                if self.session.is_some() {
                    return Err("dev.alreadyRunning");
                }
                let mut session = Session::start(&self.root)?;
                let info = session.read()?;
                self.session = Some(session);
                Ok(info)
            }
            "frick_dev_stop" => {
                drop(self.session.take());
                Ok(json!({"ok":true,"stopped":true}))
            }
            "frick_dev_check" => match self.session.as_mut() {
                Some(session) => session.command("check"),
                None => {
                    Ok(json!({"ok":false,"state":"disconnected","remedy":"Call frick_dev_start"}))
                }
            },
            _ => Err("project.denied"),
        }
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Value, &'static str> {
        let tool = self
            .tools()
            .into_iter()
            .find(|tool| tool["name"] == name)
            .ok_or("project.denied")?;
        let required = tool["inputSchema"]["required"]
            .as_array()
            .ok_or("project.invalid")?;
        if args.as_object().is_none_or(|m| m.len() != required.len())
            || required
                .iter()
                .any(|k| args[k.as_str().unwrap_or_default()].is_null())
        {
            return Err("project.invalid");
        }
        match name {
            "frick_local_apply" | "frick_local_snapshot" => self.release_action(name, args),
            name if name.starts_with("frick_dev_") => self.dev_action(name, args),
            "frick_activity" => Ok(json!({"ok":true,"events":self.audit})),
            "frick_incident" => super::incident::diagnose(
                &args["report"],
                args["tenantId"].as_str().unwrap_or_default(),
                args["traceId"].as_str().unwrap_or_default(),
            )
            .ok_or("project.invalid"),
            "frick_inspect_local" => {
                let [tenant, user] = ["tenantId", "userId"].map(|key| {
                    args[key].as_str().filter(|v| {
                        !v.is_empty()
                            && v.len() <= 128
                            && !v.starts_with('-')
                            && !v.contains(char::is_control)
                    })
                });
                self.cli(&[
                    "inspect",
                    "local",
                    "--tenant-id",
                    tenant.ok_or("project.invalid")?,
                    "--user-id",
                    user.ok_or("project.invalid")?,
                ])
            }
            "frick_context" => self.cli(&["context"]),
            "frick_capabilities" => self.cli(&["capabilities"]),
            "frick_schema" => self.cli(&["schema", "export"]),
            "frick_generate" => self.cli(&["schema", "generate"]),
            "frick_migrate_status" | "frick_migrate_up" => {
                let path = self.scratch.path().join("test.sqlite");
                self.cli(&[
                    "migrate",
                    if name == "frick_migrate_up" {
                        "up"
                    } else {
                        "status"
                    },
                    "--db-path",
                    path.to_str().ok_or("project.io")?,
                ])
            }
            "frick_change_plan" | "frick_change_apply" => {
                let input = self.scratch.path().join("change.json");
                if !args["change"].is_object() {
                    return Err("project.invalid");
                }
                fs::write(&input, args["change"].to_string()).map_err(|_| "project.io")?;
                let path = input.to_str().ok_or("project.io")?;
                if name == "frick_change_apply" {
                    let id = args["planId"]
                        .as_str()
                        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
                        .ok_or("project.invalid")?;
                    self.cli(&["change", "apply", "--input", path, "--confirm", id])
                } else {
                    self.cli(&["change", "plan", "--input", path])
                }
            }
            _ => Err("project.denied"),
        }
    }

    fn response(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id")?;
        let params = &message["params"];
        let result = match message["method"].as_str() {
            Some("initialize") => {
                json!({"protocolVersion":frick_mcp::DEFAULT_MCP_PROTOCOL_VERSION,"capabilities":{"tools":{}},"serverInfo":{"name":"frick-project","version":env!("CARGO_PKG_VERSION")}})
            }
            Some("ping") => json!({}),
            Some("tools/list") => json!({"tools":self.tools()}),
            Some("tools/call") if message["jsonrpc"] == "2.0" && !id.is_null() => {
                let name = params["name"].as_str().unwrap_or("");
                let op = match name {
                    "frick_dev_start"
                    | "frick_dev_stop"
                    | "frick_dev_check"
                    | "frick_dev_status"
                    | "frick_dev_backup"
                    | "frick_dev_restore"
                    | "frick_local_apply"
                    | "frick_local_snapshot"
                    | "frick_change_apply"
                    | "frick_generate"
                    | "frick_migrate_up" => name,
                    _ => "other",
                };
                let mut data = if name != "frick_activity" && !self.journal(op, "requested") {
                    json!({"ok":false,"code":"audit.unavailable"})
                } else {
                    self.call(name, params.get("arguments").unwrap_or(&json!({})))
                        .unwrap_or_else(|code| json!({"ok":false,"code":code}))
                };
                if name != "frick_activity" {
                    let status = if data["code"] == "project.denied" {
                        "denied"
                    } else if data["ok"] == false {
                        "failed"
                    } else {
                        "ok"
                    };
                    if !self.journal(op, status) {
                        data = json!({"ok":false,"code":"audit.outcomeUnknown"});
                    }
                    if self.audit.len() == 64 {
                        self.audit.pop_front();
                    }
                    self.audit
                        .push_back(json!({"operation":op,"status":status}));
                }
                json!({"isError":data["ok"]==false,"content":[{"type":"text","text":data.to_string()}],"structuredContent":data})
            }
            _ => {
                return Some(
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown project method"}}),
                );
            }
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

pub(super) async fn serve(parsed: &ParsedArgs) -> Result<i32, CliError> {
    if parsed.flags.keys().any(|k| {
        !matches!(
            k.as_str(),
            "project"
                | "allow-dev"
                | "allow-dev-backup"
                | "allow-dev-restore"
                | "audit-file"
                | "local-plan"
                | "allow-local-apply"
                | "allow-local-snapshot"
                | "allow-project-writes"
                | "readonly"
                | "json"
                | "pretty"
        )
    }) {
        return Err(CliError::usage(
            "Project mode cannot be combined with runtime options",
        ));
    }
    super::app_checks::reject_live()?;
    let io = |_: std::io::Error| CliError::failure("project.io", "Cannot run the local bridge");
    let root = super::project::root()
        .ok_or_else(|| CliError::refused("Open a generated project first"))?;
    let scratch = tempfile::tempdir().map_err(io)?;
    let release = LocalRelease::load(parsed, &root, scratch.path())?;
    let journal = parsed
        .flag_str("audit-file")
        .map(|path| {
            let mut options = fs::OpenOptions::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options.create_new(true).write(true).open(path).map_err(io)
        })
        .transpose()?;
    let mut project = Project {
        root,
        scratch,
        release,
        journal,
        session: None,
        recovery: [
            parsed.flag_bool_present("allow-dev-backup"),
            parsed.flag_bool_present("allow-dev-restore"),
        ],
        audit: std::collections::VecDeque::new(),
        dev: parsed.flag_bool_present("allow-dev") && !parsed.flag_bool_present("readonly"),
        writes: parsed.flag_bool_present("allow-project-writes")
            && !parsed.flag_bool_present("readonly"),
    };
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();
    while let Some(line) = lines.next_line().await.map_err(io)? {
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(message) => project.response(&message),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(answer) = answer {
            output
                .write_all(format!("{answer}\n").as_bytes())
                .await
                .map_err(io)?;
            output.flush().await.map_err(io)?;
        }
    }
    Ok(EXIT_OK)
}

struct Session {
    child: std::process::Child,
    output: std::io::BufReader<std::process::ChildStdout>,
    _dir: tempfile::TempDir,
}
impl Session {
    fn start(root: &std::path::Path) -> Result<Self, &'static str> {
        let dir = tempfile::tempdir().map_err(|_| "dev.io")?;
        fs::create_dir(dir.path().join(".frick")).map_err(|_| "dev.io")?;
        for file in ["schema.json", ".frick/starter.json"] {
            fs::copy(root.join(file), dir.path().join(file)).map_err(|_| "dev.io")?;
        }
        let mut cmd = Command::new("python3");
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().starts_with("FRICK_") {
                cmd.env_remove(k);
            }
        }
        let mut child = cmd
            .current_dir(dir.path())
            .args([
                "-I",
                "-c",
                include_str!("../starter/local.py"),
                "--use-export",
                "--profile",
                "sqlite",
                "--session",
            ])
            .env("FRICK_PORT", "0")
            .env("FRICK_ENV", "test")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "dev.start")?;
        let output = std::io::BufReader::new(child.stdout.take().ok_or("dev.io")?);
        Ok(Self {
            child,
            output,
            _dir: dir,
        })
    }
    fn read(&mut self) -> Result<Value, &'static str> {
        use std::io::BufRead;
        let mut line = String::new();
        self.output.read_line(&mut line).map_err(|_| "dev.io")?;
        serde_json::from_str(&line).map_err(|_| "dev.disconnected")
    }
    fn command(&mut self, command: &str) -> Result<Value, &'static str> {
        use std::io::Write;
        self.child
            .stdin
            .as_mut()
            .ok_or("dev.disconnected")?
            .write_all(format!("{command}\n").as_bytes())
            .map_err(|_| "dev.disconnected")?;
        self.read()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}
