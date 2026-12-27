"""Repair broken starter inputs and compare redacted errors through project MCP."""
from pathlib import Path
import json
import os
import subprocess
import tempfile

env = {k:v for k,v in os.environ.items() if not k.startswith("FRICK_")}
secret = "PRIVATE_OTHER_TENANT"
with tempfile.TemporaryDirectory() as tmp:
    def invoke(*args, payload=None, success=True):
        r = subprocess.run(["frick",*args],cwd=app,env=env,input=payload,text=True,
                           capture_output=True,timeout=20)
        assert (r.returncode == 0) == success
        assert secret not in r.stdout+r.stderr
        return json.loads(r.stdout if success else r.stderr)
    app = Path(tmp)
    failure = invoke("init","probe","--port",secret,success=False)
    assert failure["error"]["recovery"]["location"]["field"] == "--port"
    assert not (app/"probe").exists()
    invoke("init","probe","--port","0")
    valid = invoke("schema","export")
    app /= "probe"
    schema = app/"schema.json"
    schema.write_text('{\n"schemaId":"' + secret + '",\n}')
    failure = invoke("schema","check",success=False)
    assert invoke("schema","check","--pretty",success=False) == failure
    hint = failure["error"]["recovery"]
    assert hint["location"]["file"] == "schema.json" and hint["location"]["line"] == 3
    message = {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"frick_schema","arguments":{}}}
    def project():
        return invoke("mcp","--project","--readonly",payload=json.dumps(message)+"\n")["result"]["structuredContent"]
    assert project()["recovery"] == hint
    schema.write_text(json.dumps(valid))
    assert invoke("schema","check")["ok"]
    assert project()["schemaId"] == valid["schemaId"]
    print("CLI and MCP repair, location parity and redaction passed")
