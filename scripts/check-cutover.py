"""Exercise a real loopback HTTP cutover between two local Frick images."""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager
from http.client import HTTPConnection, HTTPException
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
import subprocess
import sys
from threading import Thread
from time import monotonic, sleep


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=30).strip()


def fetch(port, path):
    connection = HTTPConnection("127.0.0.1", port, timeout=2)
    try:
        connection.request("GET", path)
        reply = connection.getresponse()
        if reply.status != 200:
            raise OSError("Unhealthy response")
        return reply.read(), reply.getheader("X-Backend")
    finally:
        connection.close()


def ready(port):
    try:
        status = json.loads(fetch(port, "/ready")[0])
        return status["schemaHash"] if status["status"] == "ready" else None
    except (OSError, HTTPException, KeyError, ValueError):
        return None


@contextmanager
def backend(image):
    instance = docker("run", "--pull=never", "-d", "-p", "127.0.0.1::4099",
                      "-e", "FRICK_ENV=test", "-e", "FRICK_DB_PATH=/tmp/frick.sqlite", image)
    try:
        address, port = docker("port", instance, "4099/tcp").rsplit(":", 1)
        if address != "127.0.0.1":
            raise RuntimeError("Expected a loopback port")
        for _ in range(100):
            identity = ready(int(port))
            if identity:
                yield instance, int(port), identity
                return
            sleep(.1)
        raise RuntimeError("Backend did not become ready")
    finally:
        docker("rm", "-fv", instance)


class Router(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path != "/schema":
            self.send_error(404)
            return
        label, port = self.server.target
        try:
            body, _ = fetch(port, self.path)
        except (OSError, HTTPException):
            self.send_error(503)
            return
        self.send_response(200)
        self.send_header("X-Backend", label)
        self.end_headers()
        self.wfile.write(body)


def exercise(old, new):
    _, previous, identity = old
    instance, candidate, expected = new
    if expected != identity:
        raise RuntimeError("Incompatible schema")
    with HTTPServer(("127.0.0.1", 0), Router) as proxy:
        proxy.target = ("previous", previous)
        thread = Thread(target=proxy.serve_forever, args=(.02,))
        thread.start()
        samples = []

        def sample():
            start = monotonic()
            try:
                body, label = fetch(proxy.server_port, "/schema")
                if json.loads(body)["hash"] != identity:
                    raise RuntimeError("Incompatible response")
            except (OSError, HTTPException):
                label = "unavailable"
            samples.append((start, label))
            return label

        def require_traffic(name):
            for _ in range(10):
                if sample() != name:
                    raise RuntimeError(f"Expected a successful response from {name}")
                sleep(.05)

        try:
            require_traffic("previous")
            if ready(candidate) != identity:
                raise RuntimeError("Candidate failed pre-cutover readiness")
            proxy.target = ("candidate", candidate)
            require_traffic("candidate")
            # Kill asynchronously so traffic continues while the process exits.
            with ThreadPoolExecutor(max_workers=1) as pool:
                kill = pool.submit(docker, "kill", instance)
                deadline = monotonic() + 15
                while monotonic() < deadline:
                    sample()
                    if ready(candidate) != identity:
                        break
                    sleep(.05)
                else:
                    raise RuntimeError("Expected failed readiness")
                detected = monotonic()
                if ready(previous) != identity:
                    raise RuntimeError("Previous backend failed rollback readiness")
                proxy.target = ("restored", previous)
                if sample() != "restored":
                    raise RuntimeError("Rollback failed")
                recovered = monotonic()
                if kill.result() != instance or ready(candidate):
                    raise RuntimeError("Candidate failure was not confirmed")
            require_traffic("restored")
        finally:
            proxy.shutdown()
            thread.join()
    down = [i for i, (_, label) in enumerate(samples) if label == "unavailable"]
    return {
        "requests": len(samples),
        "responses": dict(Counter(label for _, label in samples)),
        "unavailable": len(down),
        "failureDetected": True,
        "detectionToRecoveryMs": round(1000 * (recovered - detected), 1),
        "observedOutageBoundMs": None if not down else round(
            1000 * (recovered - samples[down[0] - 1][0]), 1),
    }


def main(previous, candidate):
    context = os.getenv("DOCKER_CONTEXT")
    if not context or context == "default" or os.getenv("DOCKER_HOST"):
        raise SystemExit("Select a dedicated local Docker context and unset DOCKER_HOST")
    if not docker("context", "inspect", context, "--format", "{{.Endpoints.docker.Host}}").startswith("unix://"):
        raise SystemExit("Expected local Unix socket")
    images = [docker("image", "inspect", "--format", "{{.Id}}", "--", name)
              for name in (previous, candidate)]
    if images[0] == images[1]:
        raise SystemExit("Choose two distinct images")
    with ExitStack() as stack:
        result = exercise(*(stack.enter_context(backend(image)) for image in images))
    print(json.dumps({"previous": images[0], "candidate": images[1], **result}))


if __name__ == "__main__":
    main(*sys.argv[1:])
