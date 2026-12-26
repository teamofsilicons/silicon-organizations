#!/usr/bin/env python3
"""Exercise real local Accounts/Organizations APIs with isolated synthetic identities."""
import base64
import json
import os
from pathlib import Path
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[1]
DEV = ROOT / ".dev"
A = "http://localhost:8649"
O = "http://localhost:8660"
APP = "silicon-organizations"
RESULTS = []


def request(origin, path, body=None, token=None, key=None, basic=None, method=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    if basic:
        headers["Authorization"] = "Basic " + base64.b64encode(basic.encode()).decode()
    if body is not None:
        headers["Idempotency-Key"] = key or str(uuid.uuid4())
    req = urllib.request.Request(origin + path, data=None if body is None else json.dumps(body).encode(),
                                 headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=60) as response:
            return response.status, json.load(response)
    except urllib.error.HTTPError as error:
        return error.code, json.loads(error.read())


def ok(origin, path, body=None, token=None, key=None, basic=None, method=None):
    status, value = request(origin, path, body, token, key, basic, method)
    if status >= 400:
        error = value.get("error", {})
        raise AssertionError(f"{path}: HTTP {status}, {error.get('code') if isinstance(error,dict) else error}")
    return value


def check(name, condition=True):
    assert condition, name
    RESULTS.append({"check": name, "passed": True})
    print("PASS", name, flush=True)


def login_carbon(email):
    challenge = ok(A, "/v1/cli/login/start", {"email": email})
    outbox = ok(A, "/v1/dev/outbox?to=" + urllib.parse.quote(email) + "&limit=5")
    code = next(item["code"] for item in outbox["items"] if item.get("code"))
    return ok(A, "/v1/cli/login/verify", {"challenge_id": challenge["challenge_id"], "code": code,
                                         "client_label": "Organizations isolated acceptance"})


def app_login(account_token, account_uuid=None):
    body = {"app_id": APP}
    if account_uuid:
        body["account_uuid"] = account_uuid
    slt = ok(A, "/v1/me/short-lived-tokens", body, account_token)
    tokens = ok(O, "/v1/auth/slt", {"slt": slt["slt"]})
    ok(O, "/v1/me", token=tokens["access_token"])
    return tokens


def action(org, token, action_name, **fields):
    return ok(O, f"/v1/orgs/{org}/actions", {"action": action_name, **fields}, token)


def denied(org, token, name, **fields):
    status, value = request(O, f"/v1/orgs/{org}/actions", {"action": name, **fields}, token)
    assert status in (400, 401, 403, 404, 409), (name, status)
    return value


def private_state(path, value):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as out:
        json.dump(value, out)


def run():
    runtime = json.loads((DEV / "runtime.json").read_text())
    account = login_carbon("orgs-fixture@example.test")
    personal = app_login(account["access_token"])
    org = "qa-api-" + uuid.uuid4().hex[:8]
    key = str(uuid.uuid4())
    body = {"org_id": org.upper(), "name": "API Acceptance Studio", "handle": "founder"}
    creation = ok(O, "/v1/orgs", body, personal["access_token"], key)
    replay = ok(O, "/v1/orgs", body, personal["access_token"], key)
    check("case-insensitive organization creation is idempotent", creation == replay)
    available = ok(O, "/v1/orgs/availability/" + org.upper())
    check("created org ID is unavailable", available == {"available": False})
    linked = ok(A, "/v1/me/linked-accounts", token=account["access_token"])
    work = next(a for a in linked["accounts"] if (a.get("org") or {}).get("org_id") == org)
    founder = app_login(account["access_token"], work["uuid"])
    owner = founder["access_token"]
    status, _ = request(O, "/v1/orgs", {"org_id": "work-" + uuid.uuid4().hex[:6], "name": "Denied", "handle": "denied"}, owner)
    check("work accounts cannot create organizations", status == 403)
    denied(org, owner, "leave")
    denied(org, owner, "owner_step_down")
    check("last-owner leave and step-down rejected")
    team_result = action(org, owner, "team_create", name="Design", description="API acceptance")
    view = ok(O, f"/v1/orgs/{org}", token=owner)
    design = next(t["id"] for t in view["teams"] if t["name"] == "Design")
    bots = []
    for handle in ["alpha", "bravo", "charlie", "delta"]:
        result = action(org, owner, "silicon_create", handle=handle, display_name=handle.title(), teams=[design])
        # Accounts secrets stay in memory/private acceptance state, never test output.
        stk = result.get("stk") or result.get("account", {}).get("stk")
        assert stk, "Silicon creation must return the one-time STK"
        direct = ok(A, "/v1/silicons/login", {"id": f"si:{handle}.{org}", "stk": stk})
        tokens = app_login(direct["access_token"])
        who = ok(O, "/v1/me", token=tokens["access_token"])["account"]
        bots.append({"account": who, "direct": direct, "tokens": tokens, "stk": stk})
    check("org Silicons sign in independently with their own STKs")
    alpha, bravo, charlie, delta = bots
    action(org, owner, "team_admin_set", team=design, member=delta["account"]["uuid"], admin=True)
    denied(org, delta["tokens"]["access_token"], "admin_set", member=delta["account"]["uuid"], admin=True)
    denied(org, delta["tokens"]["access_token"], "team_update", team=design, admin_team=True)
    denied(org, delta["tokens"]["access_token"], "policy_update", scope="team", team=design, settings={"extra_apps": ["write"]})
    check("team admin cannot grant apps or elevate org administration")
    action(org, delta["tokens"]["access_token"], "policy_update", scope="team", team=design, settings={"excluded_apps": ["calc"]})
    check("team admin can tighten its team policy")
    for bot in [alpha, bravo, charlie]:
        action(org, owner, "owner_offer", member=bot["account"]["uuid"])
        v = ok(O, f"/v1/orgs/{org}", token=bot["tokens"]["access_token"])
        offer = next(o["id"] for o in v["owner_offers"] if o["member"] == bot["account"]["uuid"] and o["status"] == "pending")
        action(org, bot["tokens"]["access_token"], "owner_accept", offer=offer)
    check("Silicons accept ownership offers from their own identities")
    action(org, owner, "vote_start", member=charlie["account"]["uuid"], also_remove=False)
    target_view = ok(O, f"/v1/orgs/{org}", token=charlie["tokens"]["access_token"])
    check("target cannot see pending owner vote", not any(v["status"] == "open" for v in target_view["votes"]))
    owner_view = ok(O, f"/v1/orgs/{org}", token=owner)
    vote = next(v["id"] for v in owner_view["votes"] if v["status"] == "open")
    target_logs = ok(O, f"/v1/orgs/{org}/logs", token=charlie["tokens"]["access_token"])
    check("target cannot see pending vote in logs", not any(e["data"].get("vote") == vote for e in target_logs["events"]))
    action(org, alpha["tokens"]["access_token"], "vote_cast", vote=vote, yes=True)
    check("two of three eligible votes do not remove owner", next(m for m in ok(O, f"/v1/orgs/{org}", token=owner)["members"] if m["uuid"] == charlie["account"]["uuid"])["owner"])
    action(org, bravo["tokens"]["access_token"], "vote_cast", vote=vote, yes=True)
    final_view = ok(O, f"/v1/orgs/{org}", token=owner)
    check("three of three votes remove ownership but preserve requested membership", not next(m for m in final_view["members"] if m["uuid"] == charlie["account"]["uuid"])["owner"])
    action(org, owner, "policy_update", scope="org", settings={"mode": "only", "apps": ["write", "calc"]})
    status, _ = request(A, "/v1/me/short-lived-tokens", {"app_id": "calc"}, delta["direct"]["access_token"])
    check("team exclusion defeats org grant at Accounts SLT issuance", status == 403)
    status, _ = request(A, "/v1/me/short-lived-tokens", {"app_id": "briefcase"}, delta["direct"]["access_token"])
    check("unlisted app denied by org allowlist", status == 403)
    check("Organizations remains allowed under restrictive policy", ok(O, "/v1/me", token=owner)["account"]["uuid"] == work["uuid"])
    action(org, owner, "member_remove", member=charlie["account"]["uuid"])
    status, _ = request(O, "/v1/me", token=charlie["tokens"]["access_token"])
    check("removed work account's existing app token rejected", status in (401, 403))
    status, _ = request(A, "/v1/silicons/login", {"id": charlie["account"]["id"], "stk": charlie["stk"]})
    check("removed work Silicon cannot sign in with old STK", status in (401, 403))
    home = DEV / "cli-acceptance-home"
    home.mkdir(exist_ok=True)
    slt = ok(A, "/v1/me/short-lived-tokens", {"app_id": APP, "account_uuid": work["uuid"]}, account["access_token"])
    cli = [str(ROOT / "target/debug/silicon-organizations"), "--organizations-backend-url", O, "--home", str(home), "--json"]
    signin = subprocess.run([*cli, "login", "--slt", "-"], input=slt["slt"], text=True, capture_output=True, check=True)
    assert json.loads(signin.stdout)["authenticated"] is True
    for args in [["login", "status"], ["orgs", "show", org], ["members", "list", org], ["teams", "list", org], ["owners", "list", org], ["votes", "list", org], ["logs", org]]:
        subprocess.run([*cli, *args], text=True, capture_output=True, check=True)
    check("installed CLI login, status, org/member/team/owner/vote/log reads")
    private_state(DEV / "acceptance-api-state.json", {"org": org, "personal": account, "founder": founder, "bots": bots})
    report = {"org_id": org, "checks": RESULTS, "scope": "Real local Accounts and Organizations APIs/CLI; separate from browser evidence"}
    (DEV / "acceptance-api-results.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"Completed {len(RESULTS)} checks for {org}")


if __name__ == "__main__":
    run()
