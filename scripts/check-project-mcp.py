"""Exercise CLI parity and permission boundaries on a disposable starter."""
import json
import os
from pathlib import Path
import subprocess
import tempfile


def cli(*args):
    return json.loads(subprocess.check_output(["frick", *args]))


def rpc(options, calls):
    lines = [json.dumps({"jsonrpc": "2.0", "id": i, "method": "tools/call",
                         "params": {"name": name, "arguments": args}})
             for i, (name, args) in enumerate(calls)]
    output = subprocess.check_output(["frick", "mcp", "--project", *options],
                                     input="\n".join(lines) + "\n", text=True)
    assert len(output.splitlines()) == len(calls)
    return [json.loads(line)["result"]["structuredContent"] for line in output.splitlines()]


with tempfile.TemporaryDirectory() as tmp:
    os.chdir(tmp)
    cli("init", "bridge", "--no-install", "--crate-deps", "path")
    os.chdir("bridge")
    subprocess.run(["cargo", "run", "--quiet"], check=True)
    reads = [("frick_context", {}), ("frick_schema", {}), ("frick_capabilities", {})]
    assert rpc([], reads) == [cli("context"), cli("schema", "export"), cli("capabilities")]
    report = {"recentErrors": [
        {"tenantId": "t", "message": "SENTINEL", "context": {"traceId": "m", "failedJobs": 1}},
        {"tenantId": "u", "context": {"traceId": "m", "status": 403}}]}
    Path("incident.json").write_text(json.dumps(report))
    incident, = rpc([], [("frick_incident", {"tenantId": "t", "traceId": "m", "report": report})])
    assert incident == cli("inspect", "incident", "--input", "incident.json", "--tenant-id", "t", "--trace-id", "m")
    assert incident["matched"] == 1 and "SENTINEL" not in json.dumps(incident)
    assert [f["code"] for f in incident["findings"]] == ["worker.failed"]
    audit = Path(tmp) / "audit.jsonl"
    hidden = "HIDDEN-ARGUMENT"
    denied, = rpc(["--audit-file", str(audit), "--readonly", "--allow-local-apply"],
                  [("frick_local_apply", {"planId":hidden})])
    assert denied["code"] == "project.denied" and hidden not in audit.read_text()
    assert [json.loads(line)["status"] for line in audit.read_text().splitlines()] == ["requested", "denied"]
    assert audit.stat().st_mode & 0o077 == 0
    writes = ["--allow-project-writes"]
    for options in [[], writes + ["--readonly"]]:
        result = rpc(options, [("frick_generate", {}), ("frick_migrate_up", {}), ("frick_change_apply", {})])
        assert all(r["code"] == "project.denied" for r in result)
    change = {"objects": [{"name": "Task", "policy": "owner", "fields": [{"name": "title", "kind": "string"}]}]}
    Path("change.json").write_text(json.dumps(change, separators=(",", ":"), sort_keys=True))
    preview = cli("change", "plan", "--input", "change.json")
    plan, apply, generated, up, status, bad = rpc(writes, [
        ("frick_change_plan", {"change": change}),
        ("frick_change_apply", {"change": change, "planId": preview["planId"]}),
        ("frick_generate", {}), ("frick_migrate_up", {}), ("frick_migrate_status", {}),
        ("frick_migrate_up", {"dbPath": "unsafe.sqlite"})])
    assert preview == plan and apply["applied"] and generated["ok"]
    assert up["applied"] and not status["pending"] and bad["code"] == "project.invalid"
    assert not Path("unsafe.sqlite").exists()
    print("Discovery, write denials, plan parity, generation and isolated migration passed")
    probes = [("frick_dev_check", {}), ("frick_dev_start", {}), ("frick_dev_check", {}),
              ("frick_dev_stop", {}), ("frick_dev_check", {})]
    assert rpc(writes, probes[1:2])[0]["code"] == "project.denied"
    before, start, denial, stop, after = rpc(["--allow-dev"], probes)
    assert before["state"] == after["state"] == "disconnected"
    assert start["accounts"] == 2 and denial["anonymousRead"] == 401 and stop["stopped"]
    assert not Path(".frick/local").exists()
    print("Isolated development lifecycle and denial trace passed")

    import secrets
    import urllib.request
    import urllib.error

    flags = ["--allow-dev", "--allow-dev-backup", "--allow-dev-restore"]
    backup = ("frick_dev_backup", {})
    restore = ("frick_dev_restore", {"snapshotId": "0" * 32})
    for perms in [flags[1:], flags[:1], flags + ["--readonly"], writes]:
        a, b, audit = rpc(perms, [backup, restore, ("frick_activity", {})])
        assert a["code"] == b["code"] == "project.denied"
        assert [evt["status"] for evt in audit["events"]] == ["denied", "denied"]
    assert rpc(flags[:2], [restore])[0]["code"] == "project.denied"
    assert rpc(flags[::2], [backup])[0]["code"] == "project.denied"
    with subprocess.Popen(["frick", "mcp", "--project", *flags], text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
        def call(name, **args):
            process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                            "params": {"name": name, "arguments": args}}) + "\n")
            process.stdin.flush()
            return json.loads(process.stdout.readline())["result"]["structuredContent"]

        url = call("frick_dev_start")["url"]
        assert url.startswith("http://127.0.0.1:")
        info = call("frick_dev_status")
        assert info["ok"] and info["migrations"] and "events" in info and info["objects"] == 0
        snapshot = call("frick_dev_backup")["snapshotId"]
        handle = "test" + secrets.token_hex(6)
        password = secrets.token_hex(20)
        client = urllib.request.build_opener(urllib.request.ProxyHandler({}))

        def auth(route, **args):
            req = urllib.request.Request(url + "/auth/" + route, json.dumps(args).encode(),
                                         {"Content-Type": "application/json"})
            with client.open(req, timeout=5) as response:
                return json.load(response)["sessionToken"]

        assert auth("signup", handle=handle, password=password, displayName="Test")
        assert call("frick_dev_restore", snapshotId="0" * 32)["code"] == "dev.staleSnapshot"
        assert auth("login", identity=handle, password=password)
        assert call("frick_dev_restore", snapshotId=snapshot)["restored"]
        assert call("frick_dev_restore", snapshotId=snapshot)["code"] == "dev.staleSnapshot"
        try:
            auth("login", identity=handle, password=password)
            raise AssertionError("post-snapshot account survived rollback")
        except urllib.error.HTTPError as error:
            assert error.code == 401
        assert call("frick_dev_check")["ok"]
        for _ in range(65):
            assert call(password)["code"] == "project.denied"
        history = call("frick_activity")["events"]
        assert len(history) == 64 and history == [{"operation": "other", "status": "denied"}] * 64
        assert call("frick_dev_stop")["stopped"]
    print("Separate permissions, one-use restore, real account rollback and redacted history passed")
