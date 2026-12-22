//! Offline guidance bundled with the matching CLI build.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use serde_json::json;

pub(crate) const TOPICS: &[&str] = &["auth", "sharing", "offline"];

pub(crate) fn show(parsed: &ParsedArgs, out: &mut Output, explain: bool) -> Result<i32, CliError> {
    let Some(topic) = parsed.positional(0) else {
        out.emit(&json!({"version":env!("CARGO_PKG_VERSION"),"topics":TOPICS,"platforms":["typescript","swift","kotlin"]}));
        return Ok(EXIT_OK);
    };
    macro_rules! examples {
        ($name:literal) => {
            [
                include_str!(concat!("../examples/", $name, ".ts")),
                include_str!(concat!("../examples/", $name, ".swift")),
                include_str!(concat!("../examples/", $name, ".kt")),
            ]
        };
    }
    let (summary, check, examples) = match topic {
        "auth" => (
            "Authenticate against the app server. Web clients install the returned session. Native clients can log in directly. Never log credentials or session tokens.",
            "Check that the returned user and tenant match the intended account before syncing.",
            examples!("auth"),
        ),
        "sharing" => (
            "An authenticated recipient in the same tenant can redeem an invitation once. Use a different account from the owner. Web uses the HTTP route and protocol types.",
            "Check the grant permission and record ID. Reusing the same token should fail.",
            examples!("sharing"),
        ),
        "offline" => (
            "Resume with the same account and compatible schema after connectivity returns. Web reconnects and resends queued changes. Native clients explicitly flush pending appends.",
            "Wait for acknowledgement and read the change on a second client. A socket opening alone does not prove delivery.",
            examples!("offline"),
        ),
        _ => {
            return Err(CliError::usage_with(
                "Unknown topic",
                json!({"topics":TOPICS}),
            ));
        }
    };
    let mut record =
        json!({"version":env!("CARGO_PKG_VERSION"),"topic":topic,"summary":summary,"verify":check});
    if !explain {
        let sources = json!({"typescript":examples[0],"swift":examples[1],"kotlin":examples[2]});
        if let Some(platform) = parsed.flag_str("platform") {
            let code = sources.get(platform).ok_or_else(|| {
                CliError::usage("Expected --platform typescript, swift or kotlin")
            })?;
            record["platform"] = json!(platform);
            record["code"] = code.clone();
        } else {
            record["examples"] = sources;
        }
    }
    out.emit(&record);
    Ok(EXIT_OK)
}
