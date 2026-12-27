"""Single-host Docker deployment. Only consume CLI-validated input via stdin."""
import hashlib
import json
import os
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.request

request = json.load(sys.stdin)
plan = request["plan"]
config = plan["inputs"]
local = config["environment"] == "local"
name = "frick-" + plan["planId"][:16]
server, proxy, volume = name + "-app", name + "-tls", name + "-data"
image, gateway = config["image"], plan["proxyImage"]
port = config["port"]
url = "https://" + config["host"] + (":" + port if local else "")
directory = Path(config["backup-dir"])
step = "preflight"


def docker(*args, data=None, timeout=60):
    return subprocess.run(["docker", "--context", config["target"], *args], input=data,
                          check=True, capture_output=True, timeout=timeout).stdout


def ready():
    for _ in range(60):
        try:
            value = json.loads(docker("exec", server, "curl", "-fsS", "--max-time", "2",
                                      "http://127.0.0.1:4099/ready"))
            if value["status"] == "ready" and value["schemaHash"] == plan["schema"]["hash"]:
                return
        except subprocess.CalledProcessError:
            pass
        time.sleep(.4)
    raise RuntimeError()


def backup():
    destination = directory / (name + "-" + str(time.time_ns()) + ".tar")
    docker("stop", "-t", "30", server)
    try:
        with tempfile.NamedTemporaryFile(dir=directory, delete=False) as stream:
            tmp = Path(stream.name)
            try:
                subprocess.run(["docker", "--context", config["target"], "run", "--rm", "--network", "none",
                                "-v", volume + ":/data:ro", "--entrypoint", "tar", image,
                                "-C", "/data", "-cf", "-", "."], check=True, timeout=300,
                               stdout=stream, stderr=subprocess.DEVNULL)
                stream.flush()
                os.fsync(stream.fileno())
                if not stream.tell():
                    raise RuntimeError()
                tmp.rename(destination)
            finally:
                tmp.unlink(missing_ok=True)
    finally:
        docker("start", server)
    ready()
    return destination


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def tls():
    with tempfile.TemporaryDirectory() as tmp:
        ca = Path(tmp) / "ca.crt"
        for _ in range(60):
            try:
                if local:
                    docker("cp", proxy + ":/data/caddy/pki/authorities/local/root.crt", str(ca))
                context = ssl.create_default_context(cafile=str(ca) if local else None)
                client = urllib.request.build_opener(NoRedirect(), urllib.request.ProxyHandler({}),
                                                      urllib.request.HTTPSHandler(context=context))
                with client.open(url + "/ready", timeout=3) as response:
                    if json.load(response)["schemaHash"] == plan["schema"]["hash"]:
                        return client
            except (OSError, subprocess.CalledProcessError):
                pass
            time.sleep(1)
    raise RuntimeError()


def apply():
    global step
    if not directory.is_dir() or directory.is_symlink():
        raise RuntimeError()
    with tempfile.TemporaryFile(dir=directory):
        pass
    if docker("image", "inspect", "-f", "{{.Id}}", image).decode().strip() != image:
        raise RuntimeError()
    if volume in docker("volume", "ls", "-q").decode().splitlines():
        raise RuntimeError()
    step = "network"
    docker("network", "create", name)
    # Only the proxy joins this network. Trust the visitor addresses it passes
    # on, or everyone would share its address and one sign-in limit.
    subnets = docker("network", "inspect", "-f", "{{range .IPAM.Config}}{{.Subnet}},{{end}}", name)
    step = "storage"
    docker("volume", "create", volume)
    step = "server"
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        (folder / "schema.json").write_text(json.dumps(request["schema"]))
        (folder / "admin").write_text(request["credentials"]["admin"])
        (folder / "admin").chmod(0o600)
        docker("create", "--name", server, "--network", name, "--restart", "unless-stopped",
               "-v", volume + ":/var/lib/frick", "-e", "FRICK_ENV=production",
               "-e", "FRICK_ALLOWED_ORIGINS=" + url, "-e", "FRICK_DEMO_AUTH_ENABLED=false",
               "-e", "FRICK_TRUSTED_PROXIES=" + subnets.decode().strip(),
               "-e", "FRICK_DB_PATH=/var/lib/frick/app.sqlite", "-e", "FRICK_SCHEMA_PATH=/schema.json",
               "--entrypoint", "sh", image, "-ec",
               'export FRICK_ADMIN_TOKEN="$(cat /admin)" && exec frick-server')
        docker("cp", str(folder / "admin"), server + ":/admin")
        docker("cp", str(folder / "schema.json"), server + ":/schema.json")
        docker("start", server)
        ready()
        step = "backup"
        archive = backup()
        step = "proxy"
        rule = "tls internal" if local else ""
        (folder / "Caddyfile").write_text("https://" + config["host"] + " {\n" + rule +
                                          "\nreverse_proxy " + server + ":4099\n}\n")
        ports = ["-p", "127.0.0.1:" + port + ":443"] if local else ["-p", "443:443", "-p", "80:80"]
        docker("create", "--name", proxy, "--network", name, "--restart", "unless-stopped",
               "-v", name + "-certs:/data", *ports, gateway)
        docker("cp", str(folder / "Caddyfile"), proxy + ":/etc/caddy/Caddyfile")
        docker("start", proxy)
        step = "tls"
        tls()
        return archive


def verify():
    global step
    step = "image"
    state = json.loads(docker("inspect", server))[0]
    if state["Image"] != image or not state["State"]["Running"]:
        raise RuntimeError()
    step = "archive"
    ref = request["credentials"]["snapshot"]
    archive = Path(ref["backup"])
    if archive.parent != directory or archive.is_symlink() or not archive.name.startswith(name + "-"):
        raise RuntimeError()
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != ref["backupSha256"]:
            raise RuntimeError()
    step = "tls"
    client = tls()
    step = "readiness"
    with client.open(url + "/ready", timeout=5) as response:
        health = json.load(response)
    if (health["status"] != "ready" or health["appliedMigrations"] != request["migrations"]
            or health["schemaId"] != plan["schema"]["id"]
            or health["schemaRevision"] != plan["schema"]["revision"]
            or health["schemaHash"] != plan["schema"]["hash"]):
        raise RuntimeError()
    step = "schema"
    with client.open(url + "/schema", timeout=5) as response:
        if json.load(response) != request["schema"]:
            raise RuntimeError()
    step = "canary"
    probe = urllib.request.Request(url + "/objects?type=Item",
                                   headers={"Authorization": "Bearer " + request["credentials"]["token"]})
    with client.open(probe, timeout=5) as response:
        if not isinstance(json.load(response)["data"], list):
            raise RuntimeError()
    print(json.dumps(dict(ok=True, planId=plan["planId"], image=image, url=url, schema=plan["schema"],
                          migrations=request["migrations"], authenticatedRead=True, checkedAt=int(time.time()),
                          backup=str(archive), backupSha256=ref["backupSha256"], volume=volume)))
    sys.exit(0)


try:
    os.umask(0o077)
    if request["action"] == "verify":
        verify()
    if request["action"] == "snapshot":
        step = "snapshot"
        if not directory.is_dir() or directory.is_symlink():
            raise RuntimeError()
        state = json.loads(docker("inspect", server))[0]
        if state["Image"] != image or not state["State"]["Running"] or not any(
                m.get("Name") == volume and m["Destination"] == "/var/lib/frick" for m in state["Mounts"]):
            raise RuntimeError()
        ready()
        archive = backup()
    else:
        archive = apply()
    with archive.open("rb") as stream:
        checksum = hashlib.file_digest(stream, "sha256").hexdigest()
    print(json.dumps(dict(ok=True, planId=plan["planId"], server=server, proxy=proxy,
                          url=url, volume=volume, backup=str(archive), backupSha256=checksum)))
except Exception:
    print(json.dumps(dict(ok=False, step=step, server=server, proxy=proxy, volume=volume)))
    sys.exit(1)
