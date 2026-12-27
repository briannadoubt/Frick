//! Analyze a caller-supplied recording without copying arbitrary values into diagnostics.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use serde_json::{Value, json};

pub(super) fn inspect(parsed: &ParsedArgs, out: &mut Output) -> Result<i32, CliError> {
    let bad =
        || CliError::usage("Supply --input <snapshot> --tenant-id <tenant> --trace-id <trace>");
    let report = parsed
        .flag_str("input")
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(bad)?;
    let result = diagnose(
        &report,
        parsed.flag_str("tenant-id").unwrap_or_default(),
        parsed.flag_str("trace-id").unwrap_or_default(),
    )
    .ok_or_else(bad)?;
    if result["state"] == "attention"
        && let Some(target) = parsed.flag_str("alert-file")
    {
        use std::io::Write;
        let failed = || {
            CliError::failure(
                "incident.delivery",
                "Select a new alert file in a writable directory",
            )
        };
        let parent = std::path::Path::new(target)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| failed())?;
        writeln!(file, "{result}").map_err(|_| failed())?;
        file.as_file().sync_all().map_err(|_| failed())?;
        file.persist_noclobber(target).map_err(|_| failed())?;
    }
    out.emit(&result);
    Ok(EXIT_OK)
}

// Preserve the order of the supplied recording. Only copy typed evidence.
fn observation(event: &Value) -> Value {
    let ctx = &event["context"];
    let mut row = json!({});
    if let Some(at) = event["at"].as_str().filter(|s| {
        s.len() <= 35
            && s.bytes()
                .all(|b| b.is_ascii_digit() || b"-:TZ.+".contains(&b))
    }) {
        row["at"] = json!(at);
    }
    for key in [
        "status",
        "clientRevision",
        "minimumClientRevision",
        "attempt",
        "failedJobs",
        "lagMs",
        "utilizationPercent",
    ] {
        if let Some(n) = ctx[key].as_u64() {
            row[key] = json!(n);
        }
    }
    for key in ["connected", "retryable"] {
        if let Some(v) = ctx[key].as_bool() {
            row[key] = json!(v);
        }
    }
    row["kind"] = json!(
        if ctx["failedJobs"].is_number() || ctx["jobState"] == "deadLettered" {
            "worker"
        } else if ctx["mutationId"].is_string() || ctx["status"].is_number() {
            "mutation"
        } else {
            "sync"
        }
    );
    row
}

pub(super) fn diagnose(report: &Value, tenant: &str, trace: &str) -> Option<Value> {
    if tenant.trim().is_empty() || trace.trim().is_empty() {
        return None;
    }
    let mut timeline = Vec::new();
    let mut conflict = false;
    let mut matched = 0;
    let mut mutation = false;
    let mut denied = false;
    let mut stale = false;
    let mut lag = false;
    let mut worker = false;
    let mut saturated = false;
    let mut disconnected = false;
    for event in report["recentErrors"].as_array()? {
        let ctx = &event["context"];
        if event["tenantId"] != tenant || ctx["traceId"] != trace {
            continue;
        }
        matched += 1;
        conflict |= ctx["status"] == 409;
        if timeline.len() < 50 {
            timeline.push(observation(event));
        }
        mutation |= ctx["mutationId"].is_string();
        denied |= matches!(ctx["status"].as_u64(), Some(401 | 403)) || ctx["policy"] == "deny";
        stale |= ctx["clientRevision"]
            .as_u64()
            .zip(ctx["minimumClientRevision"].as_u64())
            .is_some_and(|(v, min)| v < min);
        lag |= ctx["lagMs"].as_u64().is_some_and(|v| v >= 5000);
        worker |=
            ctx["failedJobs"].as_u64().is_some_and(|v| v > 0) || ctx["jobState"] == "deadLettered";
        saturated |= ctx["utilizationPercent"].as_u64().is_some_and(|v| v >= 85);
        disconnected |= ctx["connected"] == false;
    }
    let mut findings = Vec::new();
    for (hit, code, step) in [
        (
            conflict,
            "mutation.conflict",
            "Reload the latest object version and reconcile before retrying",
        ),
        (
            denied,
            "access.denied",
            "Check identity, tenant, policy and current grants before retrying",
        ),
        (
            stale,
            "client.outdated",
            "Upgrade the client bindings to the supported revision",
        ),
        (
            lag,
            "sync.lag",
            "Inspect consumer lag and replay from the last acknowledged cursor",
        ),
        (
            worker,
            "worker.failed",
            "Inspect failed jobs and verify idempotency before replay",
        ),
        (
            saturated,
            "capacity.high",
            "Reduce concurrency and inspect queue and database pressure",
        ),
        (
            disconnected,
            "sync.disconnected",
            "Restore connectivity and verify reconnect with a fresh subscription",
        ),
    ] {
        if hit {
            findings.push(json!({"code":code,"next":step}));
        }
    }
    Some(
        json!({"ok":true,"timeline":timeline,"truncated":matched>timeline.len(),"matched":matched,"mutationObserved":mutation,"findings":findings,"state":if matched==0{"missing"}else if findings.is_empty(){"inconclusive"}else{"attention"}}),
    )
}

#[test]
fn alert_boundaries_and_isolation() {
    let mut r = json!({"recentErrors":[
        {"tenantId":"a","message":"private","context":{"traceId":"q","mutationId":"private","lagMs":4999,"failedJobs":0,"utilizationPercent":84}},
        {"tenantId":"b","context":{"traceId":"q","status":403}},
        {"tenantId":"a","context":{"traceId":"other","failedJobs":9}},
        {"context":{"traceId":"q","status":401}}]});
    let result = diagnose(&r, "a", "q").unwrap();
    assert_eq!(result["matched"], 1);
    assert_eq!(result["findings"], json!([]));
    assert!(!result.to_string().contains("private"));
    r["recentErrors"][0]["context"] = json!({"traceId":"q","status":403,"utilizationPercent":85,"lagMs":5000,"jobState":"deadLettered","clientRevision":1,"minimumClientRevision":2,"connected":false});
    assert_eq!(
        diagnose(&r, "a", "q").unwrap()["findings"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    assert_eq!(diagnose(&r, "missing", "q").unwrap()["state"], "missing");
}
