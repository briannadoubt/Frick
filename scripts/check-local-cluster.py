"""Exercise REST persistence across distinct local processes with disposable Postgres."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import runpy
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

if not __debug__:
    raise SystemExit("Enable assertions")
context = os.environ.get("DOCKER_CONTEXT")
if not context or context == "default" or os.environ.get("DOCKER_HOST"):
    raise SystemExit("Set DOCKER_CONTEXT to a dedicated local context and unset DOCKER_HOST")
host = subprocess.check_output(["docker", "context", "inspect", context, "--format",
                                "{{.Endpoints.docker.Host}}"], text=True).strip()
if not host.startswith("unix://"):
    raise SystemExit("Expected local Docker socket")
crates = Path(sys.argv[1]).resolve(strict=True)
env = {k: v for k, v in os.environ.items() if not k.startswith("FRICK_")}
os.umask(0o077)
with tempfile.TemporaryDirectory() as tmp:
    os.chdir(tmp)
    subprocess.run(["frick", "init", "cluster", "--clients", "react", "--no-install",
                    "--crates-dir", str(crates)], check=True, env=env, stdout=subprocess.DEVNULL)
    os.chdir("cluster")
    source = Path("src/main.rs")
    source.write_text(source.read_text().replace("        .build()", """
        .event("Updated", 1, |o| o.field(field::string("label", 1).required()))
        .stream("Changes", 1, |o| o.key_field(field::string("room", 1).required()).event("Updated"))
        .build()"""))
    subprocess.run(["cargo", "run", "--quiet"], check=True, env=env)
    lib = runpy.run_path(".frick/local.py")
    lib["CONFIG"].update(json.loads(Path(".frick/starter.json").read_text()))
    Path(".frick/local").mkdir()
    processes = []

    def start():
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        url = f"http://127.0.0.1:{port}"
        child = lib["launch"]({**env, "FRICK_PORT": str(port)})
        processes.append(child)
        lib["ready"](child, url)
        return url

    def request(url, i=None):
        client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        path = "/objects?type=Item" if i is None else "/objects/Item/row" + str(i)
        body = None if i is None else json.dumps({"title": str(i), "done": False}).encode()
        req = urllib.request.Request(url + path, body, method="GET" if i is None else "PUT",
                                     headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
        with client.open(req, timeout=10) as response:
            if i is None:
                return json.load(response)["data"]
            assert response.status == 201

    def write(nodes, indices):
        with ThreadPoolExecutor(max_workers=8) as pool:
            list(pool.map(lambda i: request(nodes[i % len(nodes)], i), indices))

    def stream(node, number=None, since=0):
        data = None
        path = "/streams/Changes/shared?since=" + str(since)
        if number is not None:
            path = "/append"
            data = json.dumps(dict(stream="Changes", key="shared", event="Updated",
                                   payload={"label": str(number)}, requestId="entry-" + str(number))).encode()
        req = urllib.request.Request(node + path, data=data,
            headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req, timeout=10) as response:
            result = json.load(response)
        return result["event"]["sequence"] if data else result["events"]

    def check_alerts(node, position, committed):
        # Saturate a bounded consumer pool while withholding the cursor.
        capacity = 8
        release = threading.Event()
        occupied = threading.Barrier(capacity + 1, timeout=15)

        def consumer():
            occupied.wait()
            assert release.wait(timeout=15)
            return stream(node, since=position)

        with ThreadPoolExecutor(max_workers=capacity) as pool:
            futures = [pool.submit(consumer) for _ in range(capacity)]
            occupied.wait()
            busy = sum(task.running() for task in futures)
            time.sleep(5)
            lag = int((time.monotonic() - committed) * 1000)
            release.set()
            assert all([e["sequence"] for e in task.result()] == [3] for task in futures)
        assert not stream(node, since=3)
        observation = {"traceId":"consumer", "lagMs":lag, "utilizationPercent":busy*100//capacity}
        report = Path("observed.json")
        report.write_text(json.dumps({"recentErrors":[{"tenantId":"local","context":observation}]}))
        args = ["frick","inspect","incident","--tenant-id","local","--trace-id","consumer",
                "--input",str(report),"--alert-file","attention.json"]
        result = json.loads(subprocess.check_output(args))
        assert result == json.loads(Path("attention.json").read_text())
        assert {item["code"] for item in result["findings"]} == {"sync.lag","capacity.high"}
        print(f"Local alert delivered after {lag} ms with {busy}/{capacity} consumer slots occupied. All caught up.")

    password = secrets.token_hex(24)
    db = lib["postgres"](password)
    try:
        env.update(FRICK_ENV="development", FRICK_HOST="127.0.0.1", FRICK_DB_DRIVER="postgres",
                   FRICK_DATABASE_URL=lib["database_url"](db, password), FRICK_SCHEMA_PATH="schema.json",
                   FRICK_BLOB_STORAGE_PATH=str(Path.cwd() / "blobs"))
        first, second = start(), start()
        token = lib["request"](first + "/auth/signup", {"handle": "probe" + secrets.token_hex(5),
                              "password": secrets.token_hex(24), "displayName": "Probe"})["sessionToken"]
        write([first, second], range(24))
        assert stream(first, 1) == 1 and stream(second, 1) == 1
        checkpoint = stream(second)[0]["sequence"]
        processes[0].kill()
        processes[0].wait(timeout=10)
        write([second], range(24, 32))
        assert stream(second, 2) == 2
        third = start()
        assert [e["sequence"] for e in stream(third, since=checkpoint)] == [2]
        assert stream(third, 2) == 2
        write([second, third], range(32, 40))
        # Replace the remaining original node during a bounded burst.
        with ThreadPoolExecutor(max_workers=2) as pool:
            replacement = pool.submit(start)
            write([third], range(40, 72))
            fourth = replacement.result()
        processes[1].terminate()
        processes[1].wait(timeout=10)
        assert stream(fourth, 3) == 3
        if sys.argv[2:] == ["--alerts"]:
            check_alerts(third, 2, time.monotonic())
        for node in [third, fourth]:
            events = stream(node)
            assert [(e["sequence"],e["payload"]["label"]) for e in events] == [(1,"1"),(2,"2"),(3,"3")]
            rows = request(node)
            assert len(rows) == 72 and {row["title"] for row in rows} == {str(i) for i in range(72)}
        print("Postgres process loss and replacement passed. Both replacements read 72 writes and three deduplicated events after cursor recovery.")
    finally:
        for child in processes:
            if child.poll() is None:
                child.kill()
                child.wait()
        subprocess.run(["docker", "rm", "-fv", db], check=True, stdout=subprocess.DEVNULL)
