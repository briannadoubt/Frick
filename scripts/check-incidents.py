"""Feed synthetic DevTools events through SQLite, the CLI assembler and project MCP."""
from contextlib import closing
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile

if not __debug__:
    raise SystemExit("Enable assertions")
env = {k: v for k, v in os.environ.items() if not k.startswith("FRICK_")}


def cli(*args, payload=None):
    return json.loads(subprocess.check_output(["frick", *args], env=env, text=True, input=payload))


with tempfile.TemporaryDirectory() as tmp:
    os.chdir(tmp)
    cli("init", "drill", "--no-install", "--crate-deps", "path")
    os.chdir("drill")
    subprocess.run(["cargo", "run", "--quiet"], check=True, env=env)
    flags = ["--db-path", str(Path.cwd() / "drill.sqlite"), "--env", "development"]
    cli("migrate", "up", *flags)
    with closing(sqlite3.connect(flags[1])) as db, db:
        def event(kind, tenant="demo", traceId="trace-one", **fields):
            fields.update(traceId=traceId, token="SENSITIVE")
            db.execute("INSERT INTO devtools_events (occurred_at, kind, tenant_id, fields) VALUES (?, ?, ?, ?)",
                       (datetime.now(timezone.utc).isoformat(), kind, tenant, json.dumps(fields)))

        event("http.request", status=200, failedJobs=1)
        event("http.request", status=409, mutationId="PRIVATE")
        event("http.request", status=403, mutationId="PRIVATE", policy="deny")
        event("sync.failed", clientRevision=2, minimumClientRevision=3, lagMs=5000, connected=False)
        event("job.failed", failedJobs=1, utilizationPercent=85)
        event("job.failed", tenant="other", failedJobs=10)
        event("sync.failed", traceId="trace-two", lagMs=4999, utilizationPercent=84)
        event("job.failed", tenant=None, failedJobs=8)
    report = cli("inspect", "diagnostics", *flags)
    assert "SENSITIVE" not in json.dumps(report)
    assert len(report["recentErrors"]) == 7
    Path("report.json").write_text(json.dumps(report))

    def diagnose(tenant, trace):
        result = cli("inspect", "incident", "--input", "report.json", "--tenant-id", tenant, "--trace-id", trace)
        args = {"report": report, "tenantId": tenant, "traceId": trace}
        reply = cli("mcp", "--project", "--readonly", payload=json.dumps({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "frick_incident", "arguments": args}}) + "\n")
        assert result == reply["result"]["structuredContent"]
        assert "PRIVATE" not in json.dumps(reply)
        return result

    incident = diagnose("demo", "trace-one")
    assert len(incident["timeline"]) == 4 and any(row.get("status") == 409 for row in incident["timeline"])
    assert incident["matched"] == 4 and incident["mutationObserved"]
    assert {f["code"] for f in incident["findings"] if f["next"]} == {
        "mutation.conflict", "worker.failed", "access.denied", "sync.lag", "capacity.high", "sync.disconnected", "client.outdated"}
    assert diagnose("demo", "trace-two")["state"] == "inconclusive"
    assert diagnose("other", "trace-one")["matched"] == 1
    assert diagnose("unknown", "trace-one")["state"] == "missing"
    print("Persisted incident, seven findings, tenant/trace isolation and read-only MCP parity passed")
