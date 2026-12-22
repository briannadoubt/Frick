"""Exercise a generated React project with real local accounts on both stores."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request


def exercise(endpoint, users):
    def api(path, session=None, body=None, method=None, expected=(200, 201)):
        headers = {"Content-Type": "application/json", "X-Frick-Client-Revision": "0"}
        if session:
            headers["Authorization"] = "Bearer " + session["sessionToken"]
        req = urllib.request.Request(endpoint + path, headers=headers, method=method,
                                     data=None if body is None else json.dumps(body).encode())
        client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        try:
            response = client.open(req, timeout=10)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            if response.status not in expected:
                raise RuntimeError(f"{req.get_method()} {path}: {response.status}, expected {expected}")
            return response.status, json.load(response)

    owner, guest = [api("/auth/login", body={"identity": u["handle"], "password": u["password"]})[1]
                    for u in users]
    other = api("/auth/signup", body={"handle": "other" + secrets.token_hex(6),
                "displayName": "Other", "password": secrets.token_hex(20)})[1]
    assert len({s["userId"] for s in [owner, guest, other]}) == 3
    assert owner["tenantId"] == guest["tenantId"] == other["tenantId"]
    path = "/objects/SharedDoc/doc"
    fields = dict(ownerUserId=owner["userId"], leaderUserId=owner["userId"],
                  leaderState="false", content="{}", memberLimit=2)
    api(path + "/mutate", owner, dict(operation="create", fields=fields))

    def invite():
        return api("/share/invite", owner, dict(recordType="SharedDoc", recordId="doc",
                                                permission="write"))[1]["invitation"]["token"]

    def admit(pair):
        user, token = pair
        status, result = api("/share/accept", user, dict(token=token), expected=(201, 403))
        return status, user, result.get("grant")

    with ThreadPoolExecutor(2) as pool:
        winner, loser = sorted(pool.map(admit, [(guest, invite()), (other, invite())]), key=lambda r: r[0])
    assert winner[0] == 201 and loser[0] == 403
    editor = winner[1]

    def update(user, version, expected=(200,), **patch):
        api(path + "/mutate", user, dict(operation="update", expectedVersion=version,
                                         fields=patch), expected=expected)

    _, denial = api(path + "/mutate", editor, dict(operation="update", expectedVersion=1,
                    fields={"leaderState":"PRIVATE-PAYLOAD"}), expected=(403,))
    if Path(".frick/local/app.sqlite").exists():
        report = json.loads(subprocess.check_output(["frick","inspect","diagnostics","--db-path",
                            str(Path(".frick/local/app.sqlite").resolve()),"--env","development"]))
        assert "PRIVATE-PAYLOAD" not in json.dumps(report)
        args = {"tenantId":editor["tenantId"], "traceId":denial["requestId"], "report":report}
        msg = dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="frick_incident",arguments=args))
        result = json.loads(subprocess.check_output(["frick","mcp","--project","--readonly"], text=True,
                            input=json.dumps(msg)+"\n"))["result"]["structuredContent"]
        assert result["mutationObserved"] and {f["code"] for f in result["findings"]} == {
            "access.denied", "client.outdated"}, result
        print("Runtime refusal correlated by request ID with stale client and redacted payload",flush=True)
    update(editor, 1, (403,), leaderState="true")
    update(owner, 1, (403,), memberLimit=3)
    update(owner, 1, leaderUserId=editor["userId"])
    update(owner, 2, (403,), leaderState="true")
    update(editor, 2, leaderState="true")
    update(owner, 2, (409,), content="[]")
    update(editor, 3, leaderUserId=owner["userId"])
    api("/share/grants/" + winner[2]["id"], owner, method="DELETE")
    update(editor, 4, (403, 404), content="[]")
    assert admit((loser[1], invite()))[0] == 201
    row = api(path, owner)[1]
    assert row["version"] == 4 and row["object"]["content"] == "{}"

    path = "/objects/SharedDoc/book"
    fields.update(ledgerAccounts='["A","B"]', content="[]")
    api(path + "/mutate", owner, dict(operation="create", fields=fields))
    token = api("/share/invite", owner, dict(recordType="SharedDoc", recordId="book",
                                             permission="write"))[1]["invitation"]["token"]
    assert admit((guest, token))[0] == 201
    credit = dict(id="1", to="A", amount=10, actorUserId=owner["userId"])
    transfer = {"id": "2", "from": "A", "to": "B", "amount": 3, "actorUserId": guest["userId"]}
    update(guest, 1, (403,), content=json.dumps([credit]))
    update(guest, 1, (403,), content=json.dumps([{**credit, "actorUserId": guest["userId"]}]))
    update(owner, 1, content=json.dumps([credit]))
    update(guest, 2, content=json.dumps([credit, transfer]))
    history = [credit, transfer]
    for change in [dict(amount=8), dict(amount=0), dict(amount=-1), dict(to="C"),
                   dict(id="1"), dict(actorUserId=owner["userId"])]:
        update(guest, 3, (403,), content=json.dumps(history + [{**transfer, "id": "3", **change}]))
    update(owner, 3, (403,), content="[]")
    update(guest, 3, (403,), ledgerAccounts='["A","B","C"]')
    def withdraw(user):
        move = {"id": "3", "from": "A", "amount": 6, "actorUserId": user["userId"]}
        body = dict(operation="update", expectedVersion=3, fields=dict(content=json.dumps(history + [move])))
        return api(path + "/mutate", user, body, expected=(200, 403, 409))[0]

    with ThreadPoolExecutor(2) as pool:
        assert list(pool.map(withdraw, [owner, guest])).count(200) == 1
    stored = api(path, owner)[1]
    entries = json.loads(stored["object"]["content"])
    assert stored["version"] == 4 and entries[:2] == history and entries[2]["amount"] == 6
    update(guest, 4, (403,), content=json.dumps(entries + [{**transfer, "id": "4"}]))


if __name__ == "__main__":
    for storage in ("sqlite", "postgres"):
        with tempfile.TemporaryDirectory() as root:
            subprocess.run(["frick", "init", "collab", "--clients", "react", "--no-install",
                            "--storage", storage], cwd=root, check=True, stdout=subprocess.DEVNULL)
            app = Path(root) / "collab"
            (app / "access.py").write_text(Path(__file__).read_text())
            subprocess.run([sys.executable, ".frick/local.py", "--probe-access", "--check"],
                           cwd=app, env={**os.environ, "FRICK_PORT": "0"}, check=True)
            print(storage, "passed", flush=True)
