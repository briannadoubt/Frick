"""Exercise one-use project operations with disposable local Docker resources."""
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import tempfile

if not __debug__:
    raise SystemExit("Enable assertions")
context = os.environ["DOCKER_CONTEXT"]
if not context or context == "default" or os.environ.get("DOCKER_HOST"):
    raise SystemExit("Dedicated local Docker context required")
if not subprocess.check_output(["docker", "context", "inspect", context, "--format",
                                "{{.Endpoints.docker.Host}}"]).startswith(b"unix:///"):
    raise SystemExit("Local Docker socket required")
image = subprocess.check_output(["docker", "image", "inspect", sys.argv[1], "--format", "{{.Id}}"], text=True).strip()
host_check = Path(__file__).resolve().with_name("check-host.py")
crates = Path(sys.argv[2]).resolve(strict=True)
os.umask(0o077)
with tempfile.TemporaryDirectory() as tmp:
    folder = Path(tmp).resolve()
    os.chdir(folder)
    subprocess.run(["frick","init","trial","--no-install","--crates-dir",str(crates)],check=True,stdout=subprocess.DEVNULL)
    os.chdir("trial")
    subprocess.run(["cargo","run","--quiet"],check=True)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = str(sock.getsockname()[1])
    plan = json.loads(subprocess.check_output(["frick","deploy","plan","--environment","local","--host","localhost",
                        "--port",port,"--target",context,"--image",image,"--backup-dir",str(folder)]))
    path = folder/"plan.json"
    path.write_text(json.dumps(plan))
    key = plan["planId"]
    name = "frick-" + key[:16]
    secret = secrets.token_hex(32)
    def probe(scope, operation, denied):
        audit = folder/(scope+".jsonl")
        calls = [(denied,key),(operation,"0"*64),(operation,key),(operation,key)]
        lines = [json.dumps({"jsonrpc":"2.0","id":i,"method":"tools/call",
                 "params":{"name":tool,"arguments":{"planId":value}}}) for i,(tool,value) in enumerate(calls)]
        output = subprocess.check_output(["frick","mcp","--project","--local-plan",str(path),"--audit-file",str(audit),scope],
            input="\n".join(lines)+"\n",text=True,env={**os.environ,"FRICK_ADMIN_TOKEN":secret},timeout=240)
        result = [json.loads(line)["result"]["structuredContent"] for line in output.splitlines()]
        assert secret not in output+audit.read_text() and str(folder) not in output
        assert all(result[i]["code"]=="project.denied" for i in (0,1,3)),result
        assert result[2]["ok"] and len(result[2]["backupSha256"])==64,result
        assert [json.loads(line)["status"] for line in audit.read_text().splitlines()][1::2]==["denied","denied","ok","denied"]
    def docker(*args):
        return subprocess.run(["docker",*args],capture_output=True)
    for kind, suffix in [("network",""),("volume","-data"),("volume","-certs"),("container","-app"),("container","-tls")]:
        assert docker(kind,"inspect",name+suffix).returncode!=0
    try:
        probe("--allow-local-apply","frick_local_apply","frick_local_snapshot")
        probe("--allow-local-snapshot","frick_local_snapshot","frick_local_apply")
        print("One-use apply and snapshot, scope denial, replay and durable audit passed",flush=True)
        if sys.argv[3:]==["--rehearse"]:
            subprocess.run([sys.executable,str(host_check),str(path),"--rehearse"],check=True,stdout=subprocess.DEVNULL)
    finally:
        docker("rm","-fv",name+"-tls",name+"-app")
        docker("network","rm",name)
        docker("volume","rm",name+"-certs",name+"-data")
