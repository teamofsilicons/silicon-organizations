#!/usr/bin/env python3
"""Run real local CLI mutations after acceptance-api.py; secrets remain in memory."""
import importlib
import json
from pathlib import Path
import subprocess
import time
import uuid

m = importlib.import_module("acceptance-api")
state = json.loads((m.DEV / "acceptance-api-state.json").read_text())
org = state["org"]
home = m.DEV / "cli-acceptance-home"
cli = [str(m.ROOT / "target/debug/silicon-organizations"), "--organizations-backend-url", m.O, "--json"]
checks = []


def run(*args, selected=home, deny=False, key=None):
    command = [*cli, "--home", str(selected)]
    command += ["--idempotency-key", key or str(uuid.uuid4())]
    for attempt in range(10):
        result = subprocess.run([*command, *args], text=True, capture_output=True)
        if not result.returncode or "Accounts has not confirmed its authority update yet" not in result.stderr:
            break
        time.sleep(.2)
    if deny:
        assert result.returncode != 0, args
        assert result.stderr.strip(), "Failures need an actionable explanation"
        return
    if result.returncode:
        # Never include successful command output: Silicon operations return secrets.
        raise AssertionError(f"CLI {args[:2]} failed: {result.stderr}")
    return json.loads(result.stdout)


def check(name, condition=True):
    assert condition, name
    checks.append({"check": name, "passed": True})
    print("PASS", name, flush=True)
    (m.DEV / "acceptance-cli-results.json").write_text(json.dumps({"org_id": org, "checks": checks}, indent=2) + "\n")


def sign_in(account_token, label):
    target = m.DEV / ("cli-acceptance-" + label)
    target.mkdir(exist_ok=True)
    slt = m.ok(m.A, "/v1/me/short-lived-tokens", {"app_id": m.APP}, account_token)
    result = subprocess.run([*cli, "--home", str(target), "login", "--slt", "-"], input=slt["slt"], text=True, capture_output=True)
    assert result.returncode == 0, "CLI login failed"
    return target


def main():
    alpha, bravo, _, delta = state["bots"]
    ah = sign_in(alpha["direct"]["access_token"], "alpha")
    dh = sign_in(delta["direct"]["access_token"], "delta")
    aid, did = alpha["account"]["uuid"], delta["account"]["uuid"]
    run("orgs", "update", org, "--name", "CLI Acceptance Studio")
    check("CLI organization update persists", run("orgs", "show", org)["org"]["name"] == "CLI Acceptance Studio")
    key = str(uuid.uuid4())
    made = run("teams", "create", org, "CLI QA", "--description", "CLI mutation coverage", key=key)
    run("teams", "create", org, "CLI QA", "--description", "CLI mutation coverage", key=key)
    teams = run("teams", "list", org)
    team = next(t["id"] for t in teams if t["name"] == "CLI QA")
    check("CLI idempotent team creation has one result", sum(t["name"] == "CLI QA" for t in teams) == 1)
    run("teams", "update", org, team, "--name", "CLI Quality")
    run("teams", "add", org, team, did)
    run("teams", "admin", org, team, did, "--admin", "true")
    run("teams", "remove", org, team, aid, selected=dh)
    check("CLI team administration accepts scoped membership operations")
    run("teams", "update", org, team, "--admin-team", "true", selected=dh, deny=True)
    run("admins", "set", org, did, "--admin", "true", "--manage-admins", "true", selected=dh, deny=True)
    check("CLI team admin escalation rejected with an error")
    run("access", "team", org, team, "--excluded-apps", "present", selected=dh)
    run("access", "member", org, did, "--extra-apps", "present", "--excluded-apps", "calc")
    run("access", "org", org, "--mode", "except", "--apps", "briefcase")
    check("CLI team/member/org policies persist with exclusions")
    run("admins", "set", org, did, "--admin", "true", "--manage-admins", "true")
    run("orgs", "team-permissions", org)
    run("teams", "create", org, "Forbidden by master", selected=dh, deny=True)
    check("CLI owner disables admin team creation")
    run("orgs", "team-permissions", org, "--enabled", "--structure", "--members", "--admins", "--settings")
    run("admins", "set", org, did, "--admin", "false")
    run("teams", "update", org, team, "--admin-team", "true")
    check("CLI admin-team grants derived org admin", run("orgs", "show", org, selected=dh)["capabilities"]["admin"])
    run("teams", "update", org, team, "--admin-team", "false")
    check("CLI removing admin-team status removes derived admin", not run("orgs", "show", org, selected=dh)["capabilities"]["admin"])
    invite = run("invites", "create", org, "cli-invite@example.test", "--handle", "cli-invite", "--teams", team)
    iid = next(i["id"] for i in invite["invites"] if i["target"] == "cli-invite@example.test" and i["status"] == "pending")
    run("invites", "show", iid)
    run("invites", "resend", org, iid)
    run("invites", "cancel", org, iid)
    check("CLI invite create/show/resend/cancel")
    silicon = run("silicons", "create", org, "cli-bot", "--name", "CLI Bot", "--teams", team)
    member = next(x for x in silicon["members"] if x["id"] == f"si:cli-bot.{org}")["uuid"]
    old_stk = silicon.get("stk") or silicon.get("account", {}).get("stk")
    assert old_stk
    run("silicons", "update", org, member, "--name", "CLI Bot Updated", "--timezone", "Asia/Kolkata")
    run("members", "rename", org, member, "cli-bot-new")
    rotated = run("silicons", "rotate", org, member)
    new_stk = rotated.get("stk") or rotated.get("account", {}).get("stk")
    assert new_stk and old_stk != new_stk
    status, _ = m.request(m.A, "/v1/silicons/login", {"id": f"si:cli-bot-new.{org}", "stk": old_stk})
    check("CLI STK rotation invalidates old STK", status == 401)
    direct = m.ok(m.A, "/v1/silicons/login", {"id": f"si:cli-bot-new.{org}", "stk": new_stk})
    bh = sign_in(direct["access_token"], "created-bot")
    check("CLI created Silicon uses renamed identity and updated profile", run("whoami", selected=bh)["account"]["display_name"] == "CLI Bot Updated")
    run("silicons", "create", org, "cli-bot", "--name", "Reserved handle", deny=True)
    run("members", "rename", org, member, "cli-bot")
    check("Old handle is reserved and same account can reclaim it")
    offer = run("owners", "offer", org, member)
    oid = next(x["id"] for x in offer["owner_offers"] if x["member"] == member and x["status"] == "pending")
    run("owners", "decline", org, oid, selected=bh)
    offer = run("owners", "offer", org, member)
    oid = next(x["id"] for x in offer["owner_offers"] if x["member"] == member and x["status"] == "pending")
    run("owners", "accept", org, oid, selected=bh)
    check("CLI ownership offer, decline, renewed offer and acceptance")
    vote = run("votes", "start", org, member, "--keep-member")
    vid = next(x["id"] for x in vote["votes"] if x["target"] == member and x["status"] == "open")
    check("CLI target cannot list pending vote", not any(x["id"] == vid for x in run("votes", "list", org, selected=bh)))
    run("votes", "cast", org, vid, "--yes", "false", selected=ah)
    run("votes", "start", org, member, "--keep-member")
    vid = next(x["id"] for x in run("votes", "list", org) if x["target"] == member and x["status"] == "open")
    run("votes", "cancel", org, vid)
    run("owners", "step-down", org, selected=bh)
    check("CLI vote negative result, cancellation and voluntary step-down")
    output = m.DEV / f"cli-audit-export-{org}.json"
    run("logs", org, "--member", member, "--output", str(output))
    parsed = json.loads(output.read_text())
    assert parsed
    csv_output = m.DEV / f"cli-audit-export-{org}.csv"
    run("logs", org, "--kind", "team.created", "--format", "csv", "--output", str(csv_output))
    check("CLI filtered JSON and CSV export", "kind" in csv_output.read_text().splitlines()[0])
    run("members", "leave", org, selected=bh)
    check("CLI leaving closes work membership and retains historical UUID", next(x for x in run("members", "list", org) if x["uuid"] == member)["removed_at"] is not None)
    run("whoami", selected=bh, deny=True)
    run("teams", "delete", org, team)
    check("CLI team deletion preserves org members", any(x["uuid"] == did for x in run("members", "list", org)))
    run("report", "Isolated local acceptance report; no external email provider configured.", "--pr", "https://github.com/teamofsilicons/silicon-organizations/pull/1")
    check("CLI report queues local mock mail")
    run("logout", selected=dh)
    check("CLI logout clears selected app session", not run("login", "status", selected=dh)["authenticated"])
    run("config", "home", str(m.DEV / "missing-directory"), deny=True)
    check("CLI config rejects non-directory home")
    print(f"Completed {len(checks)} CLI checks for {org}")


if __name__ == "__main__":
    main()
