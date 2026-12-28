#!/usr/bin/env python3
"""Real local Accounts + isolated Organizations process recovery acceptance.

A fault proxy forwards genuine Accounts requests. It never fabricates identities or
successful responses. Only this test's private Organizations process is restarted.
Requires the documented dev stack plus scripts/acceptance-api.py's synthetic fixture.
"""
import concurrent.futures
import http.server
import http.client
import importlib.util
import json
import os
from pathlib import Path
import socket
import subprocess
import threading
import time
import urllib.error
import urllib.request
import uuid
from live_logo_uploads import png

ROOT = Path(__file__).resolve().parents[1]
DEV = ROOT / ".dev"
PG = Path("/opt/homebrew/opt/postgresql@16/bin")
spec = importlib.util.spec_from_file_location("acceptance", ROOT / "scripts/acceptance-api.py")
api = importlib.util.module_from_spec(spec)
spec.loader.exec_module(api)
api.O = "http://localhost:8760"
RESULTS = []


def check(name, condition=True):
    assert condition, name
    RESULTS.append({"check": name, "passed": True})
    print("PASS", name, flush=True)


class Faults:
    block_policy = False
    block_mail = False
    hold_creation = False
    creation_seen = threading.Event()
    release_creation = threading.Event()


class Proxy(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def forward(self):
        size = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(size) if size else None
        if (Faults.block_policy and self.path.endswith("/policy")) or (Faults.block_mail and self.path.endswith("/mail")):
            data = json.dumps({"error": {"code": "test_transport_outage", "message": "Controlled local transport outage", "hint": "Retry"}}).encode()
            self.send_response(503)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        headers = {k: v for k, v in self.headers.items() if k.lower() not in ("host", "connection", "content-length")}
        request = urllib.request.Request("http://localhost:8649" + self.path, data=body, headers=headers, method=self.command)
        try:
            response = urllib.request.urlopen(request, timeout=30)
        except urllib.error.HTTPError as e:
            response = e
        data = response.read()
        status = response.code
        if Faults.hold_creation and self.command == "POST" and self.path.endswith("/accounts") and "/internal/organizations/" in self.path and status < 400:
            Faults.hold_creation = False
            Faults.creation_seen.set()
            Faults.release_creation.wait(timeout=30)
        try:
            self.send_response(status)
            for k, v in response.headers.items():
                if k.lower() not in ("connection", "transfer-encoding", "content-length"):
                    self.send_header(k, v)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass

    do_GET = forward
    do_POST = forward
    do_PUT = forward
    do_PATCH = forward
    do_DELETE = forward


def sql(database, statement):
    return subprocess.check_output([str(PG / "psql"), "-h", "127.0.0.1", "-p", "5548", "-U", "postgres", "-d", database, "-Atc", statement], text=True).strip()


def ready(url):
    try:
        with urllib.request.urlopen(url, timeout=1) as response:
            return response.status == 200
    except OSError:
        return False


def run():
    for port in (8760, 8769):
        with socket.socket() as s:
            s.bind(("127.0.0.1", port))
    runtime = json.loads((DEV / "runtime.json").read_text())
    fixture = json.loads((DEV / "acceptance-api-state.json").read_text())
    first_party = api.login_carbon("orgs-fixture@example.test")["access_token"]
    suffix = uuid.uuid4().hex[:8]
    database = "organizations_recovery_" + suffix
    subprocess.run([str(PG / "createdb"), "-h", "127.0.0.1", "-p", "5548", "-U", "postgres", database], check=True)
    proxy = http.server.ThreadingHTTPServer(("127.0.0.1", 8769), Proxy)
    threading.Thread(target=proxy.serve_forever, daemon=True).start()
    env = {**os.environ, "ORGANIZATIONS_BIND": "127.0.0.1:8760", "ORGANIZATIONS_DATABASE_URL": "postgres://postgres@127.0.0.1:5548/" + database,
           "SILICON_ACCOUNTS_BACKEND_URL": "http://localhost:8769", "ORGANIZATIONS_APP_SECRET": runtime["organizations_secret"],
           "ORGANIZATIONS_SESSION_KEY": runtime["organizations_session_key"], "SILICON_ORGANIZATIONS_URL": "http://localhost:8661",
           "SILICON_TING_BACKEND_URL": "http://localhost:8662", "SILICON_APPS_BACKEND_URL": "http://localhost:8656", "ORGANIZATIONS_DELIVERY": "live"}
    process = None
    log = open(DEV / "recovery-api.log", "ab", opener=lambda name, flags: os.open(name, flags, 0o600))

    subprocess.run([str(ROOT / "target/debug/organizations-api"), "migrate"], cwd=ROOT, env=env, check=True, stdout=log, stderr=log)

    def start():
        process = subprocess.Popen([str(ROOT / "target/debug/organizations-api")], cwd=ROOT, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
        for _ in range(100):
            if ready(api.O + "/readyz"):
                return process
            assert process.poll() is None, "Recovery API exited; inspect private recovery-api.log"
            time.sleep(.1)
        raise AssertionError("Recovery API did not become ready")

    try:
        process = start()
        personal = api.app_login(first_party)
        org = "qa-rec-" + suffix
        def upload_logo():
            request = urllib.request.Request(api.O + "/v1/logos", data=png(20,20), headers={"Content-Type":"image/png","Authorization":"Bearer "+personal["access_token"],"Idempotency-Key":str(uuid.uuid4())})
            return json.load(urllib.request.urlopen(request, timeout=30))
        creation_logo = upload_logo()
        abandoned_logo = upload_logo()
        create_body={"org_id": org, "name": "Recovery acceptance", "handle": "founder", "logo_id":creation_logo["id"]}
        create_key=str(uuid.uuid4())
        Faults.hold_creation=True
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            pending=pool.submit(api.request,api.O,"/v1/orgs",create_body,personal["access_token"],create_key)
            assert Faults.creation_seen.wait(timeout=30), "The first owner was not provisioned upstream"
            process.kill();process.wait(timeout=10);Faults.release_creation.set()
            try: pending.result(timeout=10)
            except (OSError,urllib.error.URLError,http.client.RemoteDisconnected): pass
        sql(database, "update organization_logos set created_at=created_at-172800")
        process=start()
        check("pending creation keeps its uploaded logo beyond draft expiry", ready(api.O+"/v1/logos/"+creation_logo["id"]))
        for _ in range(50):
            if sql(database, "select count(*) from organization_logos where id='"+abandoned_logo["id"]+"'")=="0": break
            time.sleep(.1)
        check("expired unused logo is pruned on restart",sql(database,"select count(*) from organization_logos where id='"+abandoned_logo["id"]+"'")=="0")
        check("creation recovery status identifies pending original operation",api.ok(api.O,"/v1/creations/status?key="+create_key,token=personal["access_token"])=={"status":"pending","org_id":org})
        check("half-created org ID remains unavailable after crash",api.ok(api.O,"/v1/orgs/availability/"+org)=={"available":False})
        takeover_body = {key:value for key,value in create_body.items() if key != "logo_id"}
        status,_=api.request(api.O,"/v1/orgs",takeover_body,personal["access_token"],str(uuid.uuid4()))
        check("a different operation cannot take over a reserved organization",status==409)
        created=api.ok(api.O,"/v1/orgs",create_body,personal["access_token"],create_key)
        check("original operation recovers first ownership without duplicate work account",sql("organizations_accounts",f"select count(*) from accounts where handle='c:founder.{org}'")=="1")
        check("recovered creation attaches the original sanitized logo",created["org"]["logo_url"]==creation_logo["logo_url"])
        check("creation recovery status confirms completion",api.ok(api.O,"/v1/creations/status?key="+create_key,token=personal["access_token"])=={"status":"complete","org_id":org})
        Faults.creation_seen.clear();Faults.release_creation.clear()
        work = created["work_account"]
        owner = api.app_login(first_party, work["uuid"])["access_token"]
        team_body = {"action": "team_create", "name": "Concurrent team"}
        team_key = str(uuid.uuid4())
        with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
            responses = list(pool.map(lambda _: api.ok(api.O, f"/v1/orgs/{org}/actions", team_body, owner, team_key), range(6)))
        view = api.ok(api.O, f"/v1/orgs/{org}", token=owner)
        teams = [t for t in view["teams"] if t["name"] == "Concurrent team"]
        check("six concurrent identical-key mutations create one team", len(teams) == 1 and all(r.get("team") == teams[0]["id"] for r in responses))
        count = sql(database, f"select count(*) from audit_events where org_id='{org}' and kind='team.created'")
        check("concurrent replay produces one audit event", count == "1")
        status, _ = api.request(api.O, f"/v1/orgs/{org}/actions", {"action": "team_create", "name": "Changed input"}, owner, team_key)
        check("same key with changed input rejected", status == 409)

        api.action(org,owner,"policy_update",scope="org",settings={"mode":"only","apps":["write"]})
        Faults.hold_creation = True
        bot_key = str(uuid.uuid4())
        bot_body = {"action": "silicon_create", "handle": "recoverbot", "display_name": "Recovery bot", "teams": [teams[0]["id"]]}
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            request = pool.submit(api.request, api.O, f"/v1/orgs/{org}/actions", bot_body, owner, bot_key)
            assert Faults.creation_seen.wait(timeout=30), "Fault proxy never observed the committed Accounts creation"
            process.kill()
            process.wait(timeout=10)
            Faults.release_creation.set()
            try:
                request.result(timeout=10)
            except (OSError, urllib.error.URLError, http.client.RemoteDisconnected):
                pass
        count = sql("organizations_accounts", f"select count(*) from accounts where handle='si:recoverbot.{org}'")
        check("Accounts creation committed before Organizations process was killed", count == "1")
        check("new work account has restrictive policy before Organizations commit",sql("organizations_accounts",f"select p.mode||':'||array_to_string(p.apps,',') from organization_account_policies p join accounts a on a.uuid=p.account_uuid where a.handle='si:recoverbot.{org}'")=="only:write")
        process = start()
        recovered = api.ok(api.O, f"/v1/orgs/{org}/actions", bot_body, owner, bot_key)
        check("restart and original-key retry recover the Silicon and one-time credential", bool(recovered.get("stk")) and recovered["account"]["id"] == f"si:recoverbot.{org}")
        count = sql("organizations_accounts", f"select count(*) from accounts where handle='si:recoverbot.{org}'")
        check("cross-service recovery does not create a duplicate work account", count == "1")
        view = api.ok(api.O, f"/v1/orgs/{org}", token=owner)
        check("recovered account has one organization membership", sum(m["id"] == f"si:recoverbot.{org}" for m in view["members"]) == 1)

        Faults.block_policy = True
        policy_key = str(uuid.uuid4())
        policy_body = {"action": "policy_update", "scope": "org", "settings": {"mode": "only", "apps": ["calc"]}}
        with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
            policy_responses = list(pool.map(lambda _: api.request(api.O, f"/v1/orgs/{org}/actions", policy_body, owner, policy_key), range(6)))
        check("all concurrent policy retries report dependency failure before claiming enforcement", all(status == 503 for status, _ in policy_responses))
        check("failed authority projection remains durably queued", int(sql(database, "select count(*) from outbox where kind='policy' and status='pending'")) > 0)
        process.kill()
        process.wait(timeout=10)
        Faults.block_policy = False
        process = start()
        api.ok(api.O, f"/v1/orgs/{org}/actions", policy_body, owner, policy_key)
        check("pending authority change recovers after process restart and retry", sql(database, "select count(*) from outbox where kind='policy' and status='pending'") == "0")
        check("policy action audit is not duplicated by recovery", sql(database, f"select count(*) from audit_events where org_id='{org}' and kind='policy.org_changed'") == "2")

        # Prove new accounts inherit current restrictions before Organizations publishes membership.
        direct = api.ok(api.A, "/v1/silicons/login", {"id": recovered["account"]["id"], "stk": recovered["stk"]})
        status, _ = api.request(api.A, "/v1/me/short-lived-tokens", {"app_id": "write"}, direct["access_token"])
        check("recovered policy is enforced by real Accounts", status == 403)
        # The CLI persists a generated mutation key before transport, so a normal
        # repeated command recovers after failure without users copying any key.
        cli_home = DEV / ("recovery-cli-" + suffix)
        cli_home.mkdir(mode=0o700)
        cli_base = [str(ROOT / "target/debug/silicon-organizations"), "--home", str(cli_home), "--organizations-backend-url", api.O, "--json"]
        slt = api.ok(api.A, "/v1/me/short-lived-tokens", {"app_id": api.APP, "account_uuid": work["uuid"]}, first_party)["slt"]
        login = subprocess.run(cli_base + ["login", "--slt", "-"], input=slt, capture_output=True, text=True)
        check("CLI signs in using a private stdin-only grant", login.returncode == 0)
        cli_command = cli_base + ["access", "org", org, "--mode", "only", "--apps", "write"]
        Faults.block_policy = True
        failed = subprocess.run(cli_command, capture_output=True, text=True)
        check("CLI reports real authority transport failure", failed.returncode != 0 and "saved operation" in failed.stderr)
        pending_path = cli_home / ".organizations/pending.json"
        pending_keys = json.loads(pending_path.read_text())
        check("CLI stores one generated recovery key before retry", len(pending_keys) == 1)
        process.kill()
        process.wait(timeout=10)
        Faults.block_policy = False
        process = start()
        resumed = subprocess.run(cli_command, capture_output=True, text=True)
        check("same CLI command resumes after server restart without explicit key", resumed.returncode == 0)
        check("successful CLI recovery clears its pending operation", json.loads(pending_path.read_text()) == {})
        check("CLI recovery writes one policy audit event", sql(database, f"select count(*) from audit_events where org_id='{org}' and kind='policy.org_changed'") == "3")

        # A receipt containing an STK remains private after its requester loses
        # the authority under which that credential was generated.
        api.action(org, owner, "admin_set", member=recovered["account"]["uuid"], admin=True)
        bot = api.app_login(direct["access_token"])["access_token"]
        child_body = {"action": "silicon_create", "handle": "childbot", "display_name": "Custody replay test"}
        child_key = str(uuid.uuid4())
        child = api.ok(api.O, f"/v1/orgs/{org}/actions", child_body, bot, child_key)
        check("authorized admin receives a new Silicon credential", bool(child.get("stk")))
        api.action(org, owner, "admin_set", member=recovered["account"]["uuid"], admin=False)
        status, replay = api.request(api.O, f"/v1/orgs/{org}/actions", child_body, bot, child_key)
        check("demoted manager cannot replay a cached Silicon credential", status == 403 and "stk" not in replay)
        # A queued role notification must not retry forever after its work
        # recipient closes. Keep the actual closure notification on the private
        # linked-recipient path, even when that account has no eligible links.
        Faults.block_mail = True
        child_uuid = child["account"]["uuid"]
        api.action(org, owner, "admin_set", member=child_uuid, admin=True)
        queued = sql(database, f"select count(*) from outbox where org_id='{org}' and kind='notification' and payload->>'recipient'='{child_uuid}' and payload->>'kind'='role.changed' and status='pending'")
        check("real role notification remains queued during mail transport failure", queued == "1")
        api.action(org, owner, "member_remove", member=child_uuid)
        Faults.block_mail = False
        old_notification = f"org_id='{org}' and kind='notification' and payload->>'recipient'='{child_uuid}' and payload->>'kind'='role.changed'"
        for _ in range(100):
            if sql(database, "select status from outbox where " + old_notification) == "superseded":
                break
            time.sleep(.1)
        check("closed recipient's earlier notification becomes explicitly superseded", sql(database, "select status||':'||(sent_at is null)::text||':'||split_part(last_error,':',1) from outbox where " + old_notification) == "superseded:true:recipient_closed")
        attempts = sql(database, "select attempts from outbox where " + old_notification)
        time.sleep(3)
        check("superseded notification no longer retries", sql(database, "select attempts from outbox where " + old_notification) == attempts)
        check("closure notification remains eligible for private linked delivery", sql(database, f"select count(*) from outbox where org_id='{org}' and kind='notification' and payload->>'recipient'='{child_uuid}' and payload->>'kind'='member.removed' and status<>'superseded'") == "1")
        check("superseding notification preserves the role audit event", sql(database, f"select count(*) from audit_events where org_id='{org}' and member='{child_uuid}' and kind='admin.changed'") == "1")
        summary = {"org_id": org, "database": database, "checks": RESULTS, "scope": "Real Accounts/PostgreSQL/Ting; controlled transport failures and private Organizations SIGKILL/restart"}
        (DEV / "acceptance-recovery-results.json").write_text(json.dumps(summary, indent=2) + "\n")
        print("Completed", len(RESULTS), "recovery checks", flush=True)
    finally:
        Faults.release_creation.set()
        if process is not None and process.poll() is None:
            process.terminate()
            process.wait(timeout=10)
        proxy.shutdown()
        log.close()


if __name__ == "__main__":
    run()
