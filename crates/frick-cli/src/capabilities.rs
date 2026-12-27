//! Machine-readable contracts built from the same declarations as help and validation.
use crate::{COMMANDS, options};
use serde_json::{Value, json};

fn permissions(name: &str, action: Option<&str>) -> &'static [&'static str] {
    match (name, action) {
        ("dev", _) => &[
            "files.write",
            "project.execute",
            "network.listen",
            "docker.optional",
        ],
        ("deploy", Some("verify")) => &[
            "files.read",
            "docker.read",
            "network.request",
            "secrets.read",
        ],
        ("deploy", Some("apply" | "snapshot")) => &[
            "files.read",
            "files.write",
            "docker.write",
            "network.listen",
            "secrets.read",
        ],
        ("migrate", Some("preview"))
        | ("deploy", Some("plan"))
        | ("verify", Some("readiness" | "framework")) => &["files.read"],
        ("deploy" | "capabilities" | "examples" | "explain", _) | ("recipe", Some("list")) => &[],
        ("migrate", Some("apply"))
        | ("change" | "verify" | "recipe", _)
        | ("schema", Some("generate")) => &[
            "files.read",
            "files.write",
            "project.execute",
            "network.dependencies",
        ],
        ("init", _) => &[
            "files.read",
            "files.write",
            "network.listen",
            "network.dependencies",
            "project.execute",
            "docker.optional",
        ],
        ("scaffold" | "agents", _) | ("schema", Some("export")) => &["files.read", "files.write"],
        ("inspect", Some("app" | "incident" | "local")) | ("schema" | "lint" | "context", _) => {
            &["files.read"]
        }
        ("dashboard", _) => &["network.listen", "network.request"],
        ("mcp", _) => &[
            "network.request",
            "runtime.writeIfEnabled",
            "project.readIfEnabled",
            "project.writeIfEnabled",
        ],
        ("backup", _) => &[
            "database.open",
            "database.read",
            "files.write",
            "data.export",
        ],
        ("restore" | "reset", _) => &["files.read", "database.write", "data.replace"],
        ("migrate", Some("up")) | ("tenants", Some("create" | "set-push")) => {
            &["database.write", "files.read"]
        }
        _ => &["database.open", "database.read"],
    }
}

fn contract(name: &str, action: Option<&str>) -> Value {
    let (names, max) = options::options(name, action);
    let preview = name == "deploy" && matches!(action, None | Some("image"));
    let flags:Vec<_>=names.split_whitespace().map(|key|{
        let required=(name=="deploy" && action==Some("plan")) || match key{
            "dry-run" => preview,
            "candidate"=>name=="migrate",
            "against"=>name=="migrate" && action==Some("preview"),
            "dev"=>name=="reset",
            "names"|"snapshot"|"plan"|"input"|"confirm"=>true,
            "platform"=>name=="tenants",
            "tenant-id"|"user-id" if action==Some("local")=>true,
            "tenant-id"|"trace-id"=>action==Some("incident"),
            _=>false,
        };
        let support=match (name,key) {
            ("init","install")=>"falseOnly",
            _=>"supported"
        };
        json!({"name":key,"type":if options::boolean(key){"boolean"}else{"string"},"required":required,
            "support":support,"sensitive":matches!(key,"token"|"private-key"|"p8"|"service-account")})
    }).collect();
    let arguments: &[&str] = match (name, action) {
        ("init", _) => &["directory"],
        ("scaffold", _) => &["name"],
        ("tenants", Some("set-push" | "create")) => &["tenantId"],
        ("inspect", Some("diagnostics")) => &["[stream:key...]"],
        _ => &[],
    };
    json!({"command":name,"action":action,"arguments":arguments,
    "maxArguments":(max!=usize::MAX).then(||max.saturating_sub(usize::from(action.is_some()))),
    "flags":flags,"permissions":permissions(name,action),
    "support":if preview{"previewOnly"}else{"supported"},
    "conditions":match (name,action) {
        ("tenants",Some("set-push"))=>json!({"platform":{"apns":["p8","key-id","team-id","bundle-id"],"fcm":["service-account"],"webpush":["subject","public-key","private-key"]}}),
        ("restore",_)=>json!({"confirm":"yes"}),
        ("migrate",Some("up"))=>json!({"production":["confirm-prod"]}),
        _=>json!({})
    }})
}

pub(crate) fn record() -> Value {
    let mut commands = Vec::new();
    for command in COMMANDS {
        if command.subcommands.is_empty()
            || matches!(command.name, "deploy" | "verify" | "explain" | "examples")
        {
            commands.push(contract(command.name, None));
        }
        for action in command.subcommands {
            commands.push(contract(command.name, Some(action)));
        }
    }
    json!({"ok":true,"formatVersion":1,"cliVersion":env!("CARGO_PKG_VERSION"),
        "protocolVersion":frick_protocol::frame::PROTOCOL_VERSION,"linkedFrameworkVersion":env!("CARGO_PKG_VERSION"),
        "globalFlags":options::GLOBAL.split_whitespace().collect::<Vec<_>>(),
        "sdks":{"typescript":{"bindings":true,"sharing":"protocolTypes"},"swift":{"bindings":true,"sharing":"client"},"kotlin":{"bindings":true,"sharing":"client"}},
        "commands":commands})
}
