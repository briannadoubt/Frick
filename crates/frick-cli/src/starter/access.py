"""Access contract for the disposable owner-scoped fixture, never a remote server."""
import json
import secrets
import urllib.error
import urllib.request


def exercise(endpoint, users):
    def api(path, expected, session=None, body=None, method=None):
        headers = {"Content-Type": "application/json"}
        if session:
            headers["Authorization"] = "Bearer " + session["sessionToken"]
        request = urllib.request.Request(endpoint + path, headers=headers, method=method,
                                         data=None if body is None else json.dumps(body).encode())
        client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        try:
            response = client.open(request, timeout=5)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            if response.status != expected:
                raise RuntimeError("Unexpected access response")
            return json.load(response)

    alice, bob = [api("/auth/login", 200, body={"identity": user["handle"], "password": user["password"]})
                  for user in users]
    other = api("/auth/signup", 201, body={"handle": "other" + secrets.token_hex(5),
                "displayName": "Other", "tenantId": "other", "password": secrets.token_hex(20)})
    if alice["tenantId"] == other["tenantId"] or alice["userId"] == bob["userId"]:
        raise RuntimeError("Independent accounts required")

    path = "/objects/PrivateItem/fixture"
    query = "/objects?type=PrivateItem"
    private = {"title": "Private", "ownerUserId": alice["userId"]}
    api(query, 401)
    api(path, 401, body=private, method="PUT")
    api(path, 201, alice, private, "PUT")

    def visible(session, title):
        rows = api(query, 200, session)["data"]
        if [row["title"] for row in rows] != ([] if title is None else [title]):
            raise RuntimeError("Unexpected record visibility")

    visible(alice, "Private")
    visible(bob, None)
    visible(other, None)
    # A tenant-local key collision must neither overwrite nor disclose a different tenant's row.
    api(path, 201, other, {"title": "Other", "ownerUserId": other["userId"]}, "PUT")
    visible(other, "Other")
    visible(alice, "Private")
    invite = api("/share/invite", 201, alice, {"recordType": "PrivateItem",
                 "recordId": "fixture", "permission": "read"})["invitation"]
    grant = api("/share/accept", 201, bob, {"token": invite["token"]})["grant"]
    visible(bob, "Private")
    visible(other, "Other")
    api(path, 403, bob, private, "PUT")
    api(path, 403, bob, method="DELETE")
    api("/share/grants/" + grant["id"], 404, bob, method="DELETE")
    api("/share/grants/" + grant["id"], 200, alice, method="DELETE")
    visible(bob, None)
    visible(alice, "Private")
    invite = api("/share/invite", 201, alice, {"recordType": "PrivateItem",
                 "recordId": "fixture", "permission": "write"})["invitation"]
    grant = api("/share/accept", 201, bob, {"token": invite["token"]})["grant"]
    api(path, 200, bob, {"title": "Updated"}, "PUT")
    api(path, 403, bob, {"title": "Transfer", "ownerUserId": bob["userId"]}, "PUT")
    api("/share/grants/" + grant["id"], 200, alice, method="DELETE")
    api(path, 403, bob, private, "PUT")
    api(path, 403, bob, method="DELETE")
    visible(bob, None)
    visible(alice, "Updated")
    saved = api(path, 200, alice)
    if saved["version"] != 2 or saved["object"]["ownerUserId"] != alice["userId"]:
        raise RuntimeError("Rejected mutation changed owner or version")
