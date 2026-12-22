"""Exercise editable recipes against independent local SQLite starters."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

def cli(*args):
    return json.loads(subprocess.check_output(["frick", *args]))


def apply(names):
    args = ["--names", names]
    preview = cli("recipe", "plan", *args)
    result = cli("recipe", "apply", *args, "--confirm", preview["planId"])
    assert result["applied"] and result["recipes"] == preview["recipes"]
    return result["recipes"]


def live(names):
    server = subprocess.Popen(["frick", "dev", "--profile", "sqlite"], env={**os.environ,"FRICK_PORT":"0"},
                              stdout=subprocess.PIPE, text=True)
    try:
        endpoint = json.loads(server.stdout.readline())["url"]
        for name in names:
            subprocess.run(["node", "tests/recipe-" + name + ".check.mjs"], check=True, timeout=30,
                           env={**os.environ,"FRICK_RECIPE_TEST_URL":endpoint})
    finally:
        server.terminate()
        server.wait(timeout=15)


for index, names in enumerate(sys.argv[1:]):
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        app = "sandbox" + str(index) + str(os.getpid())
        cli("init", app, "--no-install")
        os.chdir(app)
        subprocess.run(["cargo","run","--quiet"], check=True)
        target = Path("src/recipe-sharing.mjs")
        target.write_text("custom file")
        denied = subprocess.run(["frick","recipe","plan","--names",names], capture_output=True)
        assert denied.returncode and target.read_text()=="custom file"
        target.unlink()
        installed = apply(names)
        with target.open("a") as f:
            f.write("// custom code\n")
        assert cli("recipe","plan","--names",names)["unchanged"]
        assert target.read_text().endswith("// custom code\n")
        live(installed)
        print(app, installed, "passed", flush=True)
        os.chdir(Path(tmp).parent)
