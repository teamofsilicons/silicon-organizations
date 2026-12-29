#!/usr/bin/env python3
"""Every call of the API, over HTTP, against two copies. run.sh starts it.

What is expected here comes from docs/api.md, docs/openapi.json, docs/interfaces.md, docs/model.md and
docs/app-integrations.md, not from the code. Requests take turns between the copies, and what one
copy saved is read from the other.
"""
import base64
import csv
import hashlib
import http.client
import io
import secrets
import struct
import sys
import threading
import time
import urllib.parse
import uuid
import zlib

import lib
from lib import (APP, BACKEND, COPIES, DATABASE, PAGES, RESULT, Database, Live, Org, app_session, at_once, call, carbon,
                 check, good, near, other, received, refused, saved, sign_in, unique, until)

INVALID = (400, 422)  # docs/interfaces.md: "Handle invalid input (400/422)"
NOT_YOURS = (403, 404)
JPEG = base64.b64decode(
    "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDACgcHiMeGSgjISMtKygwPGRBPDc3PHtYXUlkkYCZlo+AjIqgtObDoKrarYqMyP/L2u71////m8H////6/+b9"
    "//j/2wBDASstLTw1PHZBQXb4pYyl+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj4+Pj/wAARCAAIAAgDASIA"
    "AhEBAxEB/8QAFQABAQAAAAAAAAAAAAAAAAAAAAP/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/8QAFAEBAAAAAAAAAAAAAAAAAAAABP/EABQRAQAAAAAAAAAA"
    "AAAAAAAAAAD/2gAMAwEAAhEDEQA/AJAFDP/Z")
WEBP = base64.b64decode("UklGRh4AAABXRUJQVlA4TBEAAAAvB8ABAAdQvKIUuf+BiOh/AAA=")
GIF = base64.b64decode("R0lGODlhAQABAIAAAP///wAAACH5BAAAAAAALAAAAAABAAEAAAICRAEAOw==")
db = Database(DATABASE)


def png(width, height, color=(40, 120, 200), extra=b"", bits=8):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    pixel = bytes(color) if bits == 8 else b"".join(struct.pack(">H", c * 257) for c in (*color, 255))
    head = struct.pack(">IIBBBBB", width, height, bits, 2 if bits == 8 else 6, 0, 0, 0)
    rows = (b"\0" + pixel * width) * height
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + extra + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def ids(rows, name="uuid"):
    return [row[name] for row in rows]


def work_done(org=None):
    """Everything that would grow if an operation were done twice. What Accounts tells about the operations before
    arrives a moment later and is in the log too, so this waits for it."""
    until(lambda: lib.told(db), 20)
    if org:
        return db.rows("SELECT (SELECT count(*) FROM audit_events WHERE org_id=?) events,"
                       "(SELECT count(*) FROM outbox WHERE org_id=?) outbox,"
                       "(SELECT count(*) FROM organizations WHERE org_id=?) orgs,"
                       "(SELECT count(*) FROM organization_logos WHERE org_id=?) logos,"
                       "(SELECT max(state->>'version') FROM organizations WHERE org_id=?) version",
                       org, org, org, org, org)[0]
    return db.rows("SELECT (SELECT count(*) FROM audit_events) events,(SELECT count(*) FROM outbox) outbox,"
                   "(SELECT count(*) FROM organizations) orgs,(SELECT count(*) FROM organization_logos) logos,"
                   "(SELECT max(state->>'version') FROM organizations WHERE org_id=?) version", org or "")[0]


def same_key(name, send, change, org=None, equal=True):
    """The same key and input answers the same and does nothing twice. Other input is refused.

    send(key, copy, changed) sends the request. Gives the first answer.
    """
    key = f"test-{uuid.uuid4()}"
    first = good(send(key, 0, False), (200))
    before = work_done(org)
    second = send(key, 1, False)
    one, two = first.json, second.json if isinstance(second.json, dict) else {}
    # The answer shows the organization as it is now. Accounts tells about a changed name or photo too, and that counts up its version.
    if isinstance(one.get("org"), dict) and isinstance(two.get("org"), dict) and two["org"].get("version", 0) >= one["org"].get("version", 0):
        two = {**two, "org": {**two["org"], "version": one["org"].get("version")}}
    same = second.status == 200 and (not equal or two == one)
    differ = {k: (one.get(k, "missing"), two.get(k, "missing")) for k in sorted({*one, *two}) if one.get(k, "missing") != two.get(k, "missing")}
    check(f"{name}: the same key on the other copy gives the same answer", same, f"{second.status}, different: {differ}")
    check(f"{name}: nothing is done twice", work_done(org) == before, f"{before} then {work_done(org)}")
    if change:
        refused(f"{name}: the same key with other input is refused", send(key, 1, True), 409)
        check(f"{name}: the refused one changed nothing", work_done(org) == before)
    return first


def act_case(org, who, action, fields, saved_right, bad=(), outsiders=(), others=()):
    """One action: all its refusals first, then the good case, read through the other copy, then its key again."""
    for title, statuses, wrong in bad:
        body = {**fields, **wrong}
        body = {k: v for k, v in body.items() if v is not Ellipsis}
        refused(f"{action}: {title}", org.act(who, action, **body), statuses)
    refused(f"{action}: without sign-in", org.act(None, action, **fields), 401, "authentication_required")
    refused(f"{action}: without a key", org.act(who, action, key=None, **fields), 400)
    for title, person in outsiders:
        refused(f"{action}: {title}", org.act(person, action, **fields), NOT_YOURS)
    for title, person in others:
        refused(f"{action}: {title}", org.act(person, action, **fields), 403)
    answer = same_key(action, lambda key, copy, changed: org.act(
        who, action, key=key, copy=copy, **({**fields, "note": "other input"} if changed else fields)), True, org.id)
    result = saved_right(org.view(org.owner, copy=1), answer)
    check(f"{action}: it is saved, read from the other copy", result, f"{answer!r}")
    return answer


# ---- Public calls and sign-in ---------------------------------------------------------------------

def public():
    for copy in range(len(COPIES)):
        check(f"copy {copy + 1} says it is alive and ready",
              [call("GET", p, copy=copy).status for p in ("/healthz", "/health", "/readyz")] == [200, 200, 200])
    meta = good(call("GET", "/v1/meta"))
    check("meta names the app and both addresses",
          meta["app_id"] == APP and PAGES in str(meta.json) and BACKEND in str(meta.json), meta)
    openapi = good(call("GET", "/v1/openapi.json"))
    check("the API description is served", str(openapi["openapi"]).startswith("3.") and len(openapi["paths"]) > 20)
    apps = good(call("GET", "/v1/apps?q=brief"))
    check("app suggestions come from Apps", "briefcase" in str(apps.json) and "silicon-cells" not in str(apps.json), apps)
    near("rule", service="apps", path="/v1/apps", status=500)
    refused("app suggestions: Apps is down", call("GET", "/v1/apps?q="), 503)
    name = unique("free")
    check("a free organization ID is available", good(call("GET", f"/v1/orgs/availability/{name}")).json == {"available": True})
    check("an invalid organization ID is not available",
          good(call("GET", "/v1/orgs/availability/a%20b")).json == {"available": False})
    check("an unknown address is not found", call("GET", "/v1/nothing-here").status == 404)
    check("the developers' outbox is closed", call("GET", "/v1/dev/outbox").status == 404)
    preflight = call("OPTIONS", "/v1/orgs", headers={
        "Origin": "https://somewhere.test", "Access-Control-Request-Method": "POST",
        "Access-Control-Request-Headers": "authorization,idempotency-key,content-type"})
    check("another site may call the API from the browser",
          preflight.status == 200 and preflight.headers.get("Access-Control-Allow-Origin") in ("*", "https://somewhere.test"),
          dict(preflight.headers))
    broken = call("POST", "/v1/auth/slt", raw=b"{", headers={"Content-Type": "application/json"})
    check("a body that is no JSON is refused", 400 <= broken.status < 500, broken)
    huge = call("POST", "/v1/auth/slt", raw=b'{"slt":"' + b"x" * (1024 * 1024 + 10) + b'"}',
                headers={"Content-Type": "application/json"})
    check("a body over 1 MiB is refused", huge.status == 413, huge)


def sign_ins():
    account = near("account", kind="carbon", name=unique("robin"))
    slt = near("slt", uuid=account["uuid"])["slt"]
    last = near("received")["last"]
    first = same_key("auth/slt", lambda key, copy, _: call("POST", "/v1/auth/slt", body={"slt": slt}, key=key, copy=copy), False)
    exchanged = [c for c in received("accounts", "/v1/oauth/token", last) if not c["replayed"]]
    check("auth/slt: Accounts exchanged it once", len(exchanged) == 1, exchanged)
    for copy in range(len(COPIES)):
        me = good(call("GET", "/v1/me", first["access_token"], copy=copy))
        check(f"auth/slt: the sign-in works on copy {copy + 1}", me["account"]["uuid"] == account["uuid"], me)
    refused("auth/slt: a used token", call("POST", "/v1/auth/slt", body={"slt": slt}), (400, 401))
    refused("auth/slt: an unknown token", call("POST", "/v1/auth/slt", body={"slt": "slt_unknown"}), (400, 401))
    foreign = near("slt", uuid=account["uuid"], app="briefcase")["slt"]
    refused("auth/slt: a token for another app", call("POST", "/v1/auth/slt", body={"slt": foreign}), (400, 401))
    refused("auth/slt: no token", call("POST", "/v1/auth/slt", body={}), INVALID)
    refused("auth/slt: a wrong type", call("POST", "/v1/auth/slt", body={"slt": 5}), INVALID)
    refused("auth/slt: no key", call("POST", "/v1/auth/slt", body={"slt": slt}, key=None), 400)
    refused("auth/slt: a key of 201 characters", call("POST", "/v1/auth/slt", body={"slt": slt}, key="k" * 201), 400)
    refused("an unknown way to sign in", call("POST", "/v1/auth/magic", body={"slt": slt}), 404)

    verifier, back = secrets.token_urlsafe(48), f"{PAGES}/callback"
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()

    def code():
        return {"code": near("code", uuid=account["uuid"], redirect_uri=back, challenge=challenge)["code"],
                "redirect_uri": back, "code_verifier": verifier}
    body = code()
    tokens = same_key("auth/code", lambda key, copy, changed: call(
        "POST", "/v1/auth/code", key=key, copy=copy, body={**body, **({"redirect_uri": f"{back}2"} if changed else {})}), True)
    check("auth/code: the sign-in works", call("GET", "/v1/me", tokens["access_token"]).status == 200)
    for title, wrong in (("another verifier", {"code_verifier": "x" * 48}), ("another address", {"redirect_uri": "https://x.test"}),
                         ("an unknown code", {"code": "code_unknown"})):
        refused(f"auth/code: {title}", call("POST", "/v1/auth/code", body={**code(), **wrong}), (400, 401))
    for missing in ("code", "redirect_uri"):
        wrong = {k: v for k, v in code().items() if k != missing}
        refused(f"auth/code: no {missing}", call("POST", "/v1/auth/code", body=wrong), INVALID)

    old = tokens["refresh_token"]
    fresh = same_key("auth/refresh", lambda key, copy, _: call(
        "POST", "/v1/auth/refresh", body={"refresh_token": old}, key=key, copy=copy), False)
    check("auth/refresh: the new sign-in works", call("GET", "/v1/me", fresh["access_token"]).status == 200)
    refused("auth/refresh: an unknown token", call("POST", "/v1/auth/refresh", body={"refresh_token": "sart_x"}), (400, 401))
    refused("auth/refresh: no token", call("POST", "/v1/auth/refresh", body={}), INVALID)
    refused("auth/refresh: a used token with a new key", call("POST", "/v1/auth/refresh", body={"refresh_token": old}), (400, 401))
    refused("auth/refresh: the reuse ended that sign-in", call("GET", "/v1/me", fresh["access_token"]), 401)

    refused("auth/logout: without sign-in", call("POST", "/v1/auth/logout", body={}), 401)
    elsewhere = near("session", uuid=account["uuid"], app="briefcase")["access_token"]
    call("POST", "/v1/auth/logout", elsewhere, {})
    check("auth/logout: ends no session of another app", call("GET", "/v1/integrations/briefcase/me", elsewhere).status == 200)
    refused("auth/logout: no key", call("POST", "/v1/auth/logout", first["access_token"], {}, key=None), 400)
    good(call("POST", "/v1/auth/logout", first["access_token"], {}, copy=0))
    for copy in range(len(COPIES)):
        refused(f"auth/logout: copy {copy + 1} refuses that sign-in at once", call("GET", "/v1/me", first["access_token"], copy=copy), 401)
    replay = call("POST", "/v1/auth/slt", body={"slt": slt}, key="after-logout")
    refused("auth/logout: the used short-lived token gives no new sign-in", replay, (400, 401))


def who_may_call():
    """Every private call without sign-in and with sign-ins that do not count."""
    org = Org("harbor")
    person = org.join("quinn")
    expired = sign_in(person.uuid)
    near("expire", access_token=expired.token)
    closed = carbon("gone")
    near("close", uuid=closed.uuid)
    wrong = [("nobody", None), ("a made-up token", "eyJmade-up"), ("a session of another app", app_session(person, "briefcase")),
             ("an expired session", expired.token), ("a closed account", closed.token)]
    some, o = str(uuid.uuid4()), f"/v1/orgs/{org.id}"
    calls = [("GET", "/v1/me", None), ("GET", "/v1/orgs", None), ("POST", "/v1/orgs", {"org_id": unique("no"), "name": "No", "handle": "nobody"}),
             ("GET", "/v1/creations/status?key=some-key", None), ("GET", o, None), ("PATCH", o, {"name": "Stolen"}),
             ("POST", f"{o}/actions", {"action": "team_create", "name": "Stolen"}), ("GET", f"{o}/publishing-policy", None),
             ("GET", f"{o}/events", None), ("POST", f"{o}/events/tickets", {}), ("GET", f"{o}/logs", None),
             ("POST", "/v1/reports", {"message": "No"}), ("GET", "/v1/people", None), ("GET", f"/v1/people/resolve?id={person.uuid}", None),
             ("GET", "/v1/contacts/connection", None), ("POST", "/v1/contacts/connection", {"enabled": True}),
             ("GET", "/v1/contacts", None), ("POST", "/v1/contacts", {"id": person.id, "name": "No", "trust": 1}),
             ("GET", f"/v1/contacts/photos/{some}", None)]
    before = work_done(org.id)
    for method, path, body in calls:
        answers = [(title, call(method, path, token, body)) for title, token in wrong]
        check(f"{method} {path.split('?')[0].replace(org.id, '{org}').replace(some, '{id}')}: only with a sign-in to Organizations",
              all(a.status == 401 and a.code for _, a in answers), [(t, a) for t, a in answers if a.status != 401])
    answers = [(title, call("POST", "/v1/logos", token, raw=png(4, 4), headers={"Content-Type": "image/png"})) for title, token in wrong]
    check("POST /v1/logos: only with a sign-in to Organizations", all(a.status == 401 for _, a in answers), answers)
    refused("POST /v1/auth/logout: a missing sign-in", call("POST", "/v1/auth/logout", None, {}), 401)
    check("none of them changed anything", work_done(org.id) == before)
    near("rule", service="accounts", path="introspect|actor", status=503, times=12)
    refused("Accounts is down: this is no refusal of the person", call("GET", "/v1/me", person), 503, "accounts_unavailable")
    near("rules", clear=True)


# ---- Organizations ----------------------------------------------------------------------------------

def creating():
    founder = carbon("maya", emails=[f"{unique('maya')}@example.test"])
    stranger = carbon("ivy")
    name = unique("linden")
    body = {"org_id": name, "name": "Linden Studio", "handle": "maya"}
    for title, wrong in (("no org_id", {"org_id": ...}), ("no name", {"name": ...}), ("no handle", {"handle": ...}),
                         ("org_id is a number", {"org_id": 7}), ("org_id too short", {"org_id": "ab"}),
                         ("org_id too long", {"org_id": "a" * 31}), ("org_id with a space", {"org_id": "two words"}),
                         ("empty name", {"name": " "}), ("name of 101 characters", {"name": "n" * 101}),
                         ("handle with a dot", {"handle": "a.b.c"}), ("a logo without HTTPS", {"logo_url": "http://pictures.test/a.png"}),
                         ("a logo address of 2,100 characters", {"logo_url": "https://pictures.test/" + "a" * 2100})):
        refused(f"create: {title}", call("POST", "/v1/orgs", founder,
                                         {k: v for k, v in {**body, **wrong}.items() if v is not ...}), INVALID)
    refused("create: an unknown logo", call("POST", "/v1/orgs", founder, {**body, "logo_id": str(uuid.uuid4())}), 404)
    check("create: refused attempts reserve nothing", good(call("GET", f"/v1/orgs/availability/{name}")).json == {"available": True})
    key = f"create-{uuid.uuid4()}"
    check("creation status before: none", good(call("GET", f"/v1/creations/status?key={key}", founder))["status"] == "none")
    near("rule", service="accounts", path=f"/organizations/{name}/accounts$", status=503, times=4)
    refused("create: Accounts is down", call("POST", "/v1/orgs", founder, body, key), 503)
    status = good(call("GET", f"/v1/creations/status?key={key}", founder))
    check("creation status in between: pending", (status["status"], status["org_id"]) == ("pending", name), status)
    refused("create: somebody else cannot take the reserved ID", call("POST", "/v1/orgs", stranger, body), 409)
    near("rules", clear=True)
    first = good(call("POST", "/v1/orgs", founder, body, key, copy=0))
    check("create: the same key finishes it", first["org"]["org_id"] == name and first["switch_account_required"] is True, first)
    before = work_done(name)
    again = call("POST", "/v1/orgs", founder, body, key, copy=1)
    check("create: the same key on the other copy gives the same answer", again.json == first.json, again)
    refused("create: the same key with other input is refused", call("POST", "/v1/orgs", founder, {**body, "name": "Other"}, key), 409)
    check("create: nothing is done twice", work_done(name) == before)
    accounts = [a for a in near("state")["accounts"].values() if a["org_id"] == name]
    check("create: Accounts has exactly one work account of it", len(accounts) == 1, accounts)
    status = good(call("GET", f"/v1/creations/status?key={key}", founder, copy=1))
    check("creation status after: complete", (status["status"], status["org_id"]) == ("complete", name), status)
    check("creation status: nobody else sees it", good(call("GET", f"/v1/creations/status?key={key}", stranger)).json == {"status": "none"})
    refused("creation status: no key", call("GET", "/v1/creations/status", founder), INVALID)
    check("create: its ID is taken now", good(call("GET", f"/v1/orgs/availability/{name.upper()}")).json == {"available": False})
    refused("create: an existing ID", call("POST", "/v1/orgs", stranger, body), 409)
    owner = sign_in(first["work_account"]["uuid"])
    view = good(call("GET", f"/v1/orgs/{name}", owner, copy=1))
    check("create: the other copy shows it with its owner",
          view["org"]["name"] == "Linden Studio" and [(m["uuid"], m["owner"]) for m in view["members"]] == [(owner.uuid, True)], view)
    check("create: Accounts knows its name", near("state")["projections"][name]["name"] == "Linden Studio")
    refused("create: from a work account", call("POST", "/v1/orgs", owner, {**body, "org_id": unique("work")}), 403)
    for path in ("/v1/me", "/v1/orgs"):
        listed = good(call("GET", path, founder))
        check(f"GET {path}: the personal account sees its organization",
              [(x["org_id"], x["owner"]) for x in listed["organizations"]] == [(name, True)]
              and listed["account"]["uuid"] == founder.uuid, listed)
        check(f"GET {path}: a stranger does not", name not in str(good(call("GET", path, stranger)).json))
    silicon = near("account", kind="silicon", name=unique("bot"))
    silicon = sign_in(silicon["uuid"])
    made = good(call("POST", "/v1/orgs", silicon, {**body, "org_id": unique("robots")}))
    check("create: a Silicon can found an organization too", made["work_account"]["kind"] == "silicon", made)

    name, key = unique("race"), f"race-{uuid.uuid4()}"
    answers = at_once(4, lambda i: call("POST", "/v1/orgs", founder, {**body, "org_id": name}, key, copy=i % 2))
    check("create: the same key four times at once, on both copies, makes one",
          all(getattr(a, "status", 0) == 200 and a.json == answers[0].json for a in answers)
          and len([a for a in near("state")["accounts"].values() if a["org_id"] == name]) == 1, answers)
    name, people = unique("rush"), [carbon("rush") for _ in range(4)]
    answers = at_once(4, lambda i: call("POST", "/v1/orgs", people[i], {**body, "org_id": name}, copy=i % 2))
    check("create: four people want the same ID at once, one gets it",
          sorted(getattr(a, "status", 0) for a in answers) == [200, 409, 409, 409], answers)


def organization():
    org = Org("cedar")
    member, admin, stranger = org.join("noa"), org.join("ada", admin=True), Org("other").owner
    path = f"/v1/orgs/{org.id}"
    check("GET org: a member sees it", org.view(member)["org"]["org_id"] == org.id)
    refused("GET org: the owner of another organization", call("GET", path, stranger), NOT_YOURS)
    refused("GET org: the founder's personal account", call("GET", path, org.personal), NOT_YOURS)
    refused("GET org: an unknown one", call("GET", f"/v1/orgs/{unique('none')}", org.owner), 404)
    refused("GET org: an impossible ID", call("GET", "/v1/orgs/a%20b", org.owner), (400, 404, 422))
    for title, wrong in (("empty name", {"name": ""}), ("name of 101 characters", {"name": "n" * 101}), ("name is a number", {"name": 7}),
                         ("a logo without HTTPS", {"logo_url": "http://pictures.test/a.png"}),
                         ("one permission switch of five", {"admin_team_permissions": {"enabled": True}})):
        refused(f"PATCH org: {title}", call("PATCH", path, org.owner, wrong), INVALID)
    refused("PATCH org: a list instead of an object", call("PATCH", path, org.owner, ["name"]), INVALID)
    refused("PATCH org: a normal member", call("PATCH", path, member, {"name": "Mine"}), 403)
    refused("PATCH org: the owner of another organization", call("PATCH", path, stranger, {"name": "Mine"}), NOT_YOURS)
    refused("PATCH org: no key", call("PATCH", path, org.owner, {"name": "Mine"}, key=None), 400)
    check("PATCH org: none of these changed the name", org.view(org.owner)["org"]["name"] == "Cedar Studio")
    same_key("PATCH org", lambda key, copy, changed: call(
        "PATCH", path, org.owner, {"name": "Cedar and Sons" + "!" * changed}, key, copy), True, org.id)
    check("PATCH org: saved", org.view(org.owner, copy=1)["org"]["name"] == "Cedar and Sons")
    check("PATCH org: Accounts knows the new name", near("state")["projections"][org.id]["name"] == "Cedar and Sons")
    good(call("PATCH", path, admin, {"logo_url": "https://pictures.test/cedar.png"}))
    check("PATCH org: an admin can set a logo address", org.view(member)["org"]["logo_url"] == "https://pictures.test/cedar.png")
    good(call("PATCH", path, admin, {"logo_url": None}))
    check("PATCH org: and take it away", org.view(member)["org"]["logo_url"] is None)
    switches = {"enabled": True, "structure": True, "members": False, "admins": False, "settings": True}
    refused("PATCH org: an admin cannot change what admins may do", call("PATCH", path, admin, {"admin_team_permissions": switches}), 403)
    good(call("PATCH", path, org.owner, {"admin_team_permissions": switches}))
    check("PATCH org: the owner can", org.view(org.owner)["org"]["admin_team_permissions"] == switches)
    team = org.team()
    refused("and it counts: the admin cannot add team members now", org.act(admin, "team_member_add", team=team, member=member.uuid), 403)
    policy = f"{path}/publishing-policy"
    check("GET publishing-policy: an admin reads it", good(call("GET", policy, admin))["publishing_policy"] == {"grants": []})
    refused("GET publishing-policy: a normal member", call("GET", policy, member), 403)
    refused("GET publishing-policy: the owner of another organization", call("GET", policy, stranger), NOT_YOURS)
    refused("GET publishing-policy: an unknown organization", call("GET", f"/v1/orgs/{unique('none')}/publishing-policy", org.owner), 404)


# ---- Actions ----------------------------------------------------------------------------------------

def nobody_else(org):
    return [("the owner of another organization", nobody_else.stranger), ("the founder's personal account", org.personal)]


def teams_and_members():
    nobody_else.stranger = Org("elsewhere").owner
    org = Org("willow")
    member, admin = org.join("mina"), org.join("adam", admin=True)
    outsiders, others = nobody_else(org), [("a normal member", member)]
    unknown = str(uuid.uuid4())
    refused("actions: no action", call("POST", f"/v1/orgs/{org.id}/actions", org.owner, {}), INVALID)
    refused("actions: an unknown action", org.act(org.owner, "make_coffee"), (400, 404, 422))
    refused("actions: an unknown organization", call("POST", f"/v1/orgs/{unique('none')}/actions", org.owner, {"action": "leave"}), 404)

    def team(view, name="Design"):
        return next((t for t in view["teams"] if t["name"] == name), None)
    answer = act_case(org, org.owner, "team_create", {"name": "Design", "description": "What it looks like"},
                      lambda v, a: team(v) and team(v)["description"] == "What it looks like",
                      [("no name", INVALID, {"name": ...}), ("empty name", INVALID, {"name": ""}), ("name is a number", INVALID, {"name": 5}),
                       ("name of 101 characters", INVALID, {"name": "n" * 101}), ("description of 4,001 characters", INVALID, {"description": "d" * 4001})],
                      outsiders, others)
    design = team(org.view(org.owner))["id"]
    check("team_create: the answer names the new team", design in str(answer.json))
    refused("team_create: a name that exists", org.act(org.owner, "team_create", name="design"), 409)
    settings = {"extra_apps": ["write"], "excluded_apps": ["briefcase"]}
    act_case(org, org.owner, "team_update", {"team": design, "name": "Design", "description": "New", "settings": settings},
             lambda v, a: team(v)["description"] == "New" and team(v)["settings"]["excluded_apps"] == ["briefcase"],
             [("no team", INVALID, {"team": ...}), ("an unknown team", 404, {"team": unknown}), ("name of 101 characters", INVALID, {"name": "n" * 101}),
              ("an unknown mode", INVALID, {"settings": {"mode": "sometimes"}}), ("apps as text", INVALID, {"settings": {"extra_apps": "write"}})],
             outsiders, others)
    pair = {"team": design, "member": member.uuid}
    act_case(org, admin, "team_member_add", pair, lambda v, a: member.uuid in team(v)["members"],
             [("no member", INVALID, {"member": ...}), ("somebody who is no member", NOT_YOURS, {"member": unknown}),
              ("an unknown team", 404, {"team": unknown})], outsiders, others)
    act_case(org, org.owner, "team_admin_set", {**pair, "admin": True}, lambda v, a: member.uuid in team(v)["admins"],
             [("no admin value", INVALID, {"admin": ...}), ("admin as text", INVALID, {"admin": "yes"}),
              ("somebody who is not in the team", (400, 409, 422), {"member": admin.uuid})], outsiders)
    refused("team_admin_set: a team admin cannot make itself more", org.act(member, "admin_set", member=member.uuid, admin=True), 403)
    refused("team_update: a team admin cannot grant apps", org.act(member, "policy_update", scope="team", team=design, settings={"extra_apps": ["calc"]}), 403)
    second = org.team("print")
    refused("team_update: a team admin has no say in another team", org.act(member, "team_update", team=second, name="Mine"), NOT_YOURS)
    act_case(org, org.owner, "team_member_remove", pair,
             lambda v, a: member.uuid not in team(v)["members"] + team(v)["admins"],
             [("no team", INVALID, {"team": ...}), ("an unknown team", 404, {"team": unknown})], outsiders)
    act_case(org, org.owner, "team_delete", {"team": design}, lambda v, a: team(v) is None,
             [("no team", INVALID, {"team": ...}), ("an unknown team", 404, {"team": unknown})], outsiders, others)

    act_case(org, org.owner, "admin_set", {"member": member.uuid, "admin": True, "manage_admins": True},
             lambda v, a: [(m["admin"], m["manage_admins"]) for m in v["members"] if m["uuid"] == member.uuid] == [(True, True)],
             [("no admin value", INVALID, {"admin": ...}), ("admin as text", INVALID, {"admin": "yes"}),
              ("somebody who is no member", NOT_YOURS, {"member": unknown})], outsiders,
             [("an admin without Manage admins", admin)])
    refused("admin_set: only an owner removes a holder of Manage admins", org.act(admin, "admin_set", member=member.uuid, admin=False), 403)
    org.do(org.owner, "admin_set", member=member.uuid, admin=False, manage_admins=False)
    act_case(org, admin, "member_update", {"member": member.uuid, "settings": {"extra_apps": ["write"], "excluded_apps": ["calc"]}},
             lambda v, a: [m["settings"]["excluded_apps"] for m in v["members"] if m["uuid"] == member.uuid] == [["calc"]],
             [("no member", INVALID, {"member": ...}), ("somebody who is no member", NOT_YOURS, {"member": unknown}),
              ("apps as text", INVALID, {"settings": {"extra_apps": "write"}})], outsiders, others)
    policy = near("state")["policies"][member.uuid]
    check("member_update: Accounts has the new policy", "calc" in policy["excluded_apps"] and "write" in policy["extra_apps"], policy)
    handle = unique("minnie")
    act_case(org, org.owner, "member_rename", {"member": member.uuid, "handle": handle},
             lambda v, a: [m["id"] for m in v["members"] if m["uuid"] == member.uuid] == [f"c:{handle}.{org.id}"],
             [("no handle", INVALID, {"handle": ...}), ("handle with a dot", INVALID, {"handle": "a.b.c"}), ("handle too long", INVALID, {"handle": "h" * 31}),
              ("a taken handle", 409, {"handle": "alex"}), ("somebody who is no member", NOT_YOURS, {"member": unknown})], outsiders, others)

    act_case(org, org.owner, "policy_update", {"scope": "org", "settings": {"mode": "only", "apps": ["write", "briefcase"]}},
             lambda v, a: v["org"]["settings"]["mode"] == "only" and sorted(v["org"]["settings"]["apps"]) == ["briefcase", "write"],
             [("no scope", INVALID, {"scope": ...}), ("an unknown scope", INVALID, {"scope": "planet"}), ("no settings", INVALID, {"settings": ...}),
              ("an unknown mode", INVALID, {"settings": {"mode": "sometimes"}})], outsiders, others)
    everybody = [near("state")["policies"][u]["mode"] for u in (org.owner.uuid, member.uuid, admin.uuid)]
    check("policy_update: Accounts has it for every member", everybody == ["only"] * 3, everybody)
    good(org.act(org.owner, "policy_update", scope="member", member=member.uuid, settings={"excluded_apps": ["write"]}))
    check("policy_update: for one member", org.member(member)["settings"]["excluded_apps"] == ["write"])
    good(org.act(org.owner, "policy_update", scope="team", team=second, settings={"excluded_apps": ["calc"]}))
    check("policy_update: for one team", next(t for t in org.view(org.owner)["teams"] if t["id"] == second)["settings"]["excluded_apps"] == ["calc"])
    refused("policy_update: for an unknown team", org.act(org.owner, "policy_update", scope="team", team=unknown, settings={}), 404)

    grant = {"grants": [{"subject": {"type": "account", "id": member.uuid}, "resources": ["apps"], "permissions": ["create", "read"]}]}
    act_case(org, admin, "publishing_policy_update", {"publishing_policy": grant},
             lambda v, a: good(call("GET", f"/v1/orgs/{org.id}/publishing-policy", org.owner))["publishing_policy"]["grants"][0]["subject"]["id"] == member.uuid,
             [("no policy", INVALID, {"publishing_policy": ...}),
              ("an unknown permission", INVALID, {"publishing_policy": {"grants": [{**grant["grants"][0], "permissions": ["fly"]}]}}),
              ("nobody named", INVALID, {"publishing_policy": {"grants": [{"permissions": ["read"]}]}}),
              ("somebody who is no member", (400, 403, 404, 422), {"publishing_policy": {"grants": [{**grant["grants"][0], "subject": {"type": "account", "id": unknown}}]}})],
             outsiders, others)
    act_case(org, org.owner, "update", {"name": "Willow Works"}, lambda v, a: v["org"]["name"] == "Willow Works",
             [("another org_id", INVALID, {"org_id": "another"}), ("empty name", INVALID, {"name": ""}), ("name is a number", INVALID, {"name": 5})], outsiders, others)

    leaver = org.join("lena")
    for title, who in [("without sign-in", None), *outsiders]:
        refused(f"leave: {title}", org.act(who, "leave"), 401 if who is None else NOT_YOURS)
    org.do(leaver, "leave")
    check("leave: gone from the organization", org.member(leaver) is None)
    refused("leave: no way back", call("GET", f"/v1/orgs/{org.id}", leaver), (401, 403, 404))
    check("leave: Accounts closed the work account", near("state")["accounts"][leaver.uuid]["status"] == "deleted")
    refused("leave: the last owner cannot", org.act(org.owner, "leave"), 409)
    act_case(org, admin, "member_remove", {"member": member.uuid},
             lambda v, a: all(m["removed_at"] for m in v["members"] if m["uuid"] == member.uuid) and member.uuid not in str(v["teams"]),
             [("no member", INVALID, {"member": ...}), ("somebody who is no member", NOT_YOURS, {"member": unknown}),
              ("an admin cannot remove an owner", 403, {"member": org.owner.uuid})], outsiders, others)
    kinds = {e["kind"] for e in org.logs(org.owner)}
    wanted = {"org.created", "team.created", "team.updated", "team.deleted", "admin.changed", "member.updated", "member.renamed",
              "policy.org_changed", "org.publishing_policy_updated", "org.updated", "member.joined", "invite.sent", "invite.accepted"}
    check("the log has an entry of each kind", wanted <= kinds, wanted - kinds)


def silicons():
    org = Org("maple")
    member, admin = org.join("sam"), org.join("amy", admin=True)
    outsiders, others = nobody_else(org), [("a normal member", member)]
    team, unknown = org.team(), str(uuid.uuid4())

    def one(view, uid):
        return next(m for m in view["members"] if m["uuid"] == uid)
    made = act_case(org, admin, "silicon_create", {"handle": "scout", "display_name": "Scout", "teams": [team]},
                    lambda v, a: one(v, a["account"]["uuid"])["id"] == f"si:scout.{org.id}",
                    [("no handle", INVALID, {"handle": ...}), ("no name", INVALID, {"display_name": ...}), ("handle with a dot", INVALID, {"handle": "a.b.c"}),
                     ("a taken handle", 409, {"handle": "alex"}), ("an unknown team", 404, {"teams": [unknown]}),
                     ("teams as text", INVALID, {"teams": "design"}), ("settings with an unknown mode", INVALID, {"settings": {"mode": "sometimes"}})],
                    outsiders, others)
    scout = made["account"]["uuid"]
    check("silicon_create: its STK is given once, to the creator", str(made["stk"]).startswith("stk_"))
    check("silicon_create: Accounts has exactly one", len([a for a in near("state")["accounts"].values() if a["id"] == f"si:scout.{org.id}"]) == 1)
    check("silicon_create: it is in its team", scout in next(t for t in org.view(org.owner)["teams"] if t["id"] == team)["members"])
    check("silicon_create: the STK is nowhere in the organization or its log",
          made["stk"] not in str(org.view(org.owner)) + str(org.logs(org.owner)) + str(db.rows("SELECT * FROM operations")))
    act_case(org, admin, "silicon_update", {"member": scout, "display_name": "Scout Two", "timezone": "Europe/Paris"},
             lambda v, a: one(v, scout)["display_name"] == "Scout Two" and one(v, scout)["timezone"] == "Europe/Paris",
             [("no member", INVALID, {"member": ...}), ("a Carbon", (400, 403, 422), {"member": member.uuid}), ("a picture without HTTPS", INVALID, {"pfp_url": "http://x.test/a.png"})],
             outsiders, others)
    bot = sign_in(scout)
    act_case(org, admin, "silicon_rotate", {"member": scout}, lambda v, a: str(a["stk"]).startswith("stk_") and a["stk"] != made["stk"],
             [("no member", INVALID, {"member": ...}), ("a Carbon", (400, 403, 422), {"member": member.uuid})], outsiders, others)
    refused("silicon_rotate: the old sign-in ended", call("GET", "/v1/me", bot), 401)
    strong = org.silicon("chief", admin=True)
    refused("silicon_rotate: an admin cannot take over another admin", org.act(admin, "silicon_rotate", member=strong.uuid), 403)
    peer = near("account", kind="silicon", name=unique("scout"))
    act_case(org, admin, "silicon_link", {"member": scout, "target_id": peer["id"], "target_uuid": peer["uuid"]},
             lambda v, a: a["request_id"] and peer["uuid"] not in str(v),
             [("no target", INVALID, {"target_id": ...}), ("an ID that moved to another account", 409, {"target_uuid": unknown}),
              ("an unknown target", 404, {"target_id": "si:nobody-here"}), ("a Carbon as member", (400, 403, 422), {"member": member.uuid})], outsiders, others)
    check("silicon_link: the personal Silicon is not in the log", peer["uuid"] not in str(org.logs(org.owner)) and peer["id"] not in str(org.logs(org.owner)))
    key = f"stk-{uuid.uuid4()}"
    good(org.act(admin, "silicon_rotate", key=key, member=scout))
    org.do(org.owner, "admin_set", member=admin.uuid, admin=False)
    refused("silicon_rotate: a normal member now", org.act(admin, "silicon_rotate", member=scout), 403)
    for copy in range(len(COPIES)):
        refused(f"silicon_rotate: the old key gives the STK no more, copy {copy + 1}", org.act(admin, "silicon_rotate", key=key, copy=copy, member=scout), 403)


def ownership():
    org = Org("birch")
    member, admin = org.join("owen"), org.join("abel", admin=True)
    outsiders, others = nobody_else(org), [("an admin", admin)]
    unknown = str(uuid.uuid4())
    refused("owner_step_down: the last owner cannot", org.act(org.owner, "owner_step_down"), 409)
    made = act_case(org, org.owner, "owner_offer", {"member": member.uuid},
                    lambda v, a: [(o["id"], o["status"]) for o in v["owner_offers"]] == [(a["offer"], "pending")],
                    [("no member", INVALID, {"member": ...}), ("somebody who is no member", NOT_YOURS, {"member": unknown}),
                     ("an owner already", 409, {"member": org.owner.uuid})], outsiders, others)
    offer = {"offer": made["offer"]}
    check("owner_offer: the member sees it", made["offer"] in str(org.view(member)["owner_offers"]))
    check("owner_offer: another member does not", org.view(admin)["owner_offers"] == [])
    refused("owner_accept: somebody else's offer", org.act(admin, "owner_accept", **offer), NOT_YOURS)
    act_case(org, member, "owner_accept", offer, lambda v, a: next(m for m in v["members"] if m["uuid"] == member.uuid)["owner"],
             [("no offer", INVALID, {"offer": ...}), ("an unknown offer", 404, {"offer": unknown})], outsiders)
    refused("owner_accept: the offer is used", org.act(member, "owner_accept", **offer), 409)
    declined = {"offer": org.do(member, "owner_offer", member=admin.uuid)["offer"]}
    act_case(org, admin, "owner_decline", declined, lambda v, a: not next(m for m in v["members"] if m["uuid"] == admin.uuid)["owner"],
             [("no offer", INVALID, {"offer": ...}), ("an unknown offer", 404, {"offer": unknown})], outsiders)
    refused("owner_accept: not after declining", org.act(admin, "owner_accept", **declined), 409)
    act_case(org, member, "owner_step_down", {}, lambda v, a: not next(m for m in v["members"] if m["uuid"] == member.uuid)["owner"], [], outsiders, others)


def invitations():
    org = Org("rowan")
    member, admin = org.join("ines"), org.join("arlo", admin=True)
    team, unknown = org.team(), str(uuid.uuid4())
    outsiders, others = nobody_else(org), [("a normal member", member)]
    guest = carbon("lia", emails=[f"{unique('lia')}@example.test"])

    def invite(view, uid):
        return next((i for i in view["invites"] if i["id"] == uid), None)
    made = act_case(org, admin, "invite", {"target": guest.id, "target_uuid": guest.uuid, "handle": "lia", "teams": [team], "admin": False},
                    lambda v, a: invite(v, a["invite"])["status"] == "pending" and a["acceptance_url"].startswith("https://"),
                    [("no target", INVALID, {"target": ...}), ("no handle", INVALID, {"handle": ...}), ("neither ID nor email", INVALID, {"target": "lia"}),
                     ("a Silicon", (400, 404, 422), {"target": "si:lia"}), ("a target of 321 characters", INVALID, {"target": "a" * 310 + "@example.test"}),
                     ("a taken handle", 409, {"handle": "alex"}), ("an unknown Carbon", 404, {"target": "c:nobody-here", "target_uuid": ...}),
                     ("an ID that moved to another account", 409, {"target_uuid": unknown}), ("an unknown team", 404, {"teams": [unknown]}),
                     ("teams as text", INVALID, {"teams": "design"})], outsiders, others)
    uid, path = made["invite"], f"/v1/invites/{made['invite']}"
    refused("invite: the same person again", org.act(org.owner, "invite", target=guest.id, handle="lia-two"), 409)
    context = good(call("GET", path))
    check("GET invite: public, without eligibility", (context["org_id"], context["handle"], context["status"], context["can_accept"]) == (org.id, "lia", "pending", None), context)
    check("GET invite: shows neither target nor inviter", guest.uuid not in str(context.json) and admin.uuid not in str(context.json))
    check("GET invite: the invited person can accept", good(call("GET", path, guest))["can_accept"] is True)
    check("GET invite: a stranger cannot", good(call("GET", path, nobody_else.stranger))["can_accept"] is False)
    refused("GET invite: with an ended sign-in", call("GET", path, "eyJmade-up"), 401)
    refused("GET invite: an unknown one", call("GET", f"/v1/invites/{unknown}"), 404)
    check("GET /v1/me: the invited person sees it", ids(good(call("GET", "/v1/me", guest))["invites"], "id") == [uid])
    check("GET /v1/me: nobody else does", good(call("GET", "/v1/me", member))["invites"] == [])
    for answer in ("accept", "decline"):
        refused(f"{answer}: without sign-in or proof", call("POST", f"{path}/{answer}", None, {}), 401)
        refused(f"{answer}: somebody else", call("POST", f"{path}/{answer}", carbon("thief"), {}), (401, 403))
        refused(f"{answer}: a made-up proof", call("POST", f"{path}/{answer}", None, {"invitation_proof": "sawp_made-up"}), (401, 403))
        refused(f"{answer}: no key", call("POST", f"{path}/{answer}", guest, {}, key=None), 400)
        refused(f"{answer}: an unknown invitation", call("POST", f"/v1/invites/{unknown}/{answer}", guest, {}), 404)
    refused("an unknown answer", call("POST", f"{path}/maybe", guest, {}), 404)
    act_case(org, admin, "invite_resend", {"invite": uid}, lambda v, a: invite(v, uid)["status"] == "pending",
             [("no invitation", INVALID, {"invite": ...}), ("an unknown one", 404, {"invite": unknown})], outsiders, others)
    accepted = same_key("accept", lambda key, copy, changed: call("POST", f"{path}/accept", guest, {"note": "x"} if changed else {}, key, copy), True, org.id)
    lia = sign_in(accepted["work_account"]["uuid"])
    view = org.view(org.owner, copy=1)
    check("accept: a work account in the invited team", lia.id == f"c:lia.{org.id}" and lia.uuid in next(t for t in view["teams"] if t["id"] == team)["members"])
    check("accept: the personal account stays unknown to the organization", guest.uuid not in str(view["members"]) + str(org.logs(org.owner)))
    check("accept: Accounts has exactly one work account", len([a for a in near("state")["accounts"].values() if a["id"] == lia.id]) == 1)
    refused("accept: a used invitation", call("POST", f"{path}/accept", guest, {}), 409)
    refused("decline: a used invitation", call("POST", f"{path}/decline", guest, {}), 409)
    refused("invite_resend: a used invitation", org.act(admin, "invite_resend", invite=uid), 409)

    # A person without an account proves the invited email at Accounts.
    email = f"{unique('new')}@example.test"
    uid = org.do(org.owner, "invite", target=email.upper(), handle="nico")["invite"]
    mail = until(lambda: next((d for d in near("delivered")["items"] if email in d.get("to", [])), None))
    check("invite: the mail to a new address has the acceptance address", mail and "work-invitations/" in mail["text"], mail)
    proof = near("prove", invite=uid, name="Nico")
    joined = same_key("accept as a guest", lambda key, copy, _: call("POST", f"/v1/invites/{uid}/accept", None, proof, key, copy), False, org.id)
    check("accept as a guest: signed in at once", joined["switch_account_required"] is False
          and call("GET", f"/v1/orgs/{org.id}", joined["tokens"]["access_token"]).status == 200, joined)

    other_guest = carbon("dara", emails=[f"{unique('dara')}@example.test"])
    uid = org.do(org.owner, "invite", target=other_guest.id, handle="dara")["invite"]
    declined = same_key("decline", lambda key, copy, changed: call("POST", f"/v1/invites/{uid}/decline", other_guest, {"note": "x"} if changed else {}, key, copy), True, org.id)
    check("decline: saved", declined["declined"] is True and good(call("GET", f"/v1/invites/{uid}"))["status"] == "declined")
    refused("accept: not after declining", call("POST", f"/v1/invites/{uid}/accept", other_guest, {}), 409)
    uid = org.do(org.owner, "invite", target=other_guest.id, handle="dara")["invite"]
    act_case(org, admin, "invite_cancel", {"invite": uid}, lambda v, a: invite(v, uid)["status"] == "cancelled",
             [("no invitation", INVALID, {"invite": ...}), ("an unknown one", 404, {"invite": unknown})], outsiders, others)
    refused("accept: not after cancelling", call("POST", f"/v1/invites/{uid}/accept", other_guest, {}), 409)
    uid = org.do(org.owner, "invite", target=other_guest.id, handle="dara")["invite"]
    db.rows("UPDATE organizations SET state=jsonb_set(state,ARRAY['invites',?,'expires_at'],to_jsonb(?::bigint)) WHERE org_id=?", uid, int(time.time()) - 5, org.id)
    db.rows("UPDATE invitations SET expires_at=? WHERE id=?", int(time.time()) - 5, uid)
    check("an old invitation is expired", good(call("GET", f"/v1/invites/{uid}", other_guest))["status"] == "expired")
    refused("accept: not after it expired", call("POST", f"/v1/invites/{uid}/accept", other_guest, {}), 409)
    race = carbon("race", emails=[f"{unique('race')}@example.test"])
    uid = org.do(org.owner, "invite", target=race.id, handle="racer")["invite"]
    answers = at_once(4, lambda i: call("POST", f"/v1/invites/{uid}/accept", race, {}, copy=i % 2))
    check("accept: four times at once with four keys, one work account",
          sorted(getattr(a, "status", 0) for a in answers) == [200, 409, 409, 409]
          and len([a for a in near("state")["accounts"].values() if a["id"] == f"c:racer.{org.id}"]) == 1, answers)
    inviter = org.join("tess", teams=[team], team_admins=[team])
    third = carbon("third")
    good(org.act(inviter, "invite", target=third.id, handle="third", teams=[team]))
    check("invite: a team admin can invite into its team", "third" in str(org.view(inviter)["invites"]))
    refused("invite: but not as an admin", org.act(inviter, "invite", target=carbon("x").id, handle="xavier", teams=[team], admin=True), 403)
    refused("invite: and not without its team", org.act(inviter, "invite", target=carbon("x").id, handle="xavier"), 403)


# ---- Votes --------------------------------------------------------------------------------------------

def four_owners(name):
    org = Org(name)
    return org, [org.owner] + [org.new_owner(h) for h in ("bela", "cleo", "dino")]


def owner_of(org, person):
    found = org.member(person)
    return bool(found and found["owner"])


def votes():
    org, (a, b, c, target) = four_owners("aspen")
    admin = org.join("ari", admin=True)
    outsiders, others = nobody_else(org), [("an admin", admin)]
    unknown = str(uuid.uuid4())
    made = act_case(org, a, "vote_start", {"member": target.uuid, "also_remove": False},
                    lambda v, x: [(o["id"], o["status"]) for o in v["votes"]] == [(x["vote"], "open")] and not x["immediate"],
                    [("no member", INVALID, {"member": ...}), ("somebody who is no member", NOT_YOURS, {"member": unknown}),
                     ("somebody who is no owner", (400, 409, 422), {"member": admin.uuid}), ("oneself", (400, 403, 409, 422), {"member": a.uuid})], outsiders, others)
    vote = {"vote": made["vote"]}
    refused("vote_start: a second one about the same owner", org.act(b, "vote_start", member=target.uuid), 409)
    refused("vote_cast: the starter's yes counts already", org.act(a, "vote_cast", yes=True, **vote), 409)
    act_case(org, b, "vote_cast", {**vote, "yes": True}, lambda v, x: v["votes"][0]["ballots"] == {a.uuid: True, b.uuid: True},
             [("no answer", INVALID, {"yes": ...}), ("yes as text", INVALID, {"yes": "yes"}), ("an unknown vote", 404, {"vote": unknown})], outsiders, others)
    check("two of three yes: still an owner", owner_of(org, target))
    org.do(c, "vote_cast", yes=True, **vote)
    check("three of three yes: no owner any more, still a member", org.member(target) and not owner_of(org, target))
    refused("vote_cast: the vote has ended", org.act(b, "vote_cast", yes=True, **vote), 409)

    org, (a, b, c, target) = four_owners("alder")
    cancelled = {"vote": org.do(a, "vote_start", member=target.uuid)["vote"]}
    refused("vote_cancel: only the starter", org.act(b, "vote_cancel", **cancelled), 403)
    act_case(org, a, "vote_cancel", cancelled, lambda v, x: [o["status"] for o in v["votes"]] == ["cancelled"],
             [("no vote", INVALID, {"vote": ...}), ("an unknown vote", 404, {"vote": unknown})], outsiders)
    rejected = org.do(a, "vote_start", member=target.uuid)["vote"]
    org.do(b, "vote_cast", vote=rejected, yes=False)
    status = next(v["status"] for v in org.view(a)["votes"] if v["id"] == rejected)
    check("one no of three ends the vote, because three quarters cannot be reached", status == "failed" and owner_of(org, target), status)

    # Votes that end by time: both copies look for them, one of them ends each.
    ended = org.do(a, "vote_start", member=target.uuid)["vote"]
    last = near("delivered")["last"]
    db.rows("UPDATE organizations SET state=jsonb_set(state,ARRAY['votes',?,'expires_at'],to_jsonb(?::bigint)) WHERE org_id=?", ended, int(time.time()) - 1, org.id)
    refused("vote_cast: not after its seven days", org.act(b, "vote_cast", vote=ended, yes=True), (404, 409))
    status = until(lambda: next(v["status"] for v in org.view(a)["votes"] if v["id"] == ended) == "failed", 20)
    check("a vote ends by itself after seven days", status and owner_of(org, target), org.view(a)["votes"])
    time.sleep(5)
    entries = [e for e in org.logs(a, kind="vote.failed") if e["data"].get("vote") == ended]
    check("its end is in the log once", len(entries) == 1, entries)
    keys = db.rows("SELECT payload->>'recipient' who,count(*) n FROM outbox WHERE kind='notification' AND org_id=? AND payload::text LIKE ? AND payload->>'kind'='vote.failed' GROUP BY 1",
                   org.id, f"%{ended}%")
    check("each voter is told once, the target is not", sorted(r["who"] for r in keys) == sorted([a.uuid, b.uuid, c.uuid]) and {r["n"] for r in keys} == {"1"}, keys)
    told = until(lambda: sorted({d["to_uuid"] for d in near("delivered", after=last)["items"] if ended in str(d)}) == sorted([a.uuid, b.uuid, c.uuid]))
    check("and the notifications arrived", told)
    check("the ended vote can be started again", org.act(b, "vote_start", member=target.uuid).status == 200)

    org = Org("poplar")
    second = org.new_owner("dora")
    now = org.do(org.owner, "vote_start", member=second.uuid, also_remove=True)
    check("with two owners the vote ends at once and removes the member", now["immediate"] is True and org.member(second) is None)
    refused("and the removed one is refused", call("GET", f"/v1/orgs/{org.id}", second), (401, 403, 404))

    org, (a, b, c, target) = four_owners("hazel")
    vote = org.do(a, "vote_start", member=target.uuid, also_remove=False)["vote"]
    answers = at_once(2, lambda i: org.act((b, c)[i], "vote_cast", copy=i, vote=vote, yes=True))
    entries = [e for e in org.logs(a) if e["kind"] == "owner.removed" or e["kind"] == "vote.passed"]
    check("two last votes at once, one on each copy: both count, the vote passes once",
          [getattr(x, "status", x) for x in answers] == [200, 200] and not owner_of(org, target)
          and len([e for e in entries if e["kind"] == "vote.passed"]) <= 1, (answers, entries))


# ---- The log --------------------------------------------------------------------------------------------

def logs():
    org = Org("juniper")
    member, lead = org.join("mo"), org.join("lou")
    team = org.team("ink")
    org.do(org.owner, "team_member_add", team=team, member=lead.uuid)
    org.do(org.owner, "team_admin_set", team=team, member=lead.uuid, admin=True)
    org.do(org.owner, "member_update", member=member.uuid, settings={"extra_apps": ["write"]})
    path = f"/v1/orgs/{org.id}/logs"
    check("GET logs: all that Accounts told has arrived", lib.settled(db))
    refused("GET logs: a normal member", call("GET", path, member), 403)
    refused("GET logs: the owner of another organization", call("GET", path, nobody_else.stranger), NOT_YOURS)
    every = org.logs(org.owner, copy=1)
    check("GET logs: oldest first, only of this organization", ids(every, "id") == sorted(ids(every, "id")) and every[0]["kind"] == "org.created", every[:2])
    check("GET logs: newest first", ids(org.logs(org.owner, order="desc"), "id") == ids(every, "id")[::-1])
    pages, after = [], 0
    for _ in range(len(every) + 2):
        page = good(call("GET", f"{path}?limit=3&after={after}", org.owner))
        pages += page["events"]
        after = page["next_cursor"]
        if not page["has_more"]:
            break
    check("GET logs: page by page gives every entry once", ids(pages, "id") == ids(every, "id"))
    pages, before = [], None
    for _ in range(len(every) + 2):
        page = good(call("GET", f"{path}?limit=4&order=desc" + (f"&before={before}" if before else ""), org.owner))
        pages += page["events"]
        before = page["next_cursor"]
        if not page["has_more"]:
            break
    check("GET logs: and backwards", ids(pages, "id") == ids(every, "id")[::-1])
    about = org.logs(org.owner, member=member.uuid)
    check("GET logs: of one member", about and all(member.uuid in (e["member"], e["actor"]) for e in about) and len(about) < len(every))
    check("GET logs: of one kind", {e["kind"].split(".")[0] for e in org.logs(org.owner, kind="team")} == {"team"})
    check("GET logs: of one team", team in str(org.logs(org.owner, team=team)) and "org.created" not in str(org.logs(org.owner, team=team)))
    refused("GET logs: of an unknown team", call("GET", f"{path}?team={uuid.uuid4()}", org.owner), 404)
    now = int(time.time())
    check("GET logs: from tomorrow on there is nothing", org.logs(org.owner, **{"from": now + 86400}) == [])
    check("GET logs: until now, as a date", len(org.logs(org.owner, to=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(now + 60)))) == len(every))
    refused("GET logs: a time that is none", call("GET", f"{path}?from=yesterday", org.owner), INVALID)
    export = good(call("GET", f"{path}?format=csv", org.owner))
    rows = list(csv.DictReader(io.StringIO(export.raw.decode())))
    check("GET logs: as CSV", export.headers["Content-Type"].startswith("text/csv") and [int(r["id"]) for r in rows] == ids(every, "id"), rows[:1])
    seen = org.logs(lead)
    check("GET logs: a team admin sees its team", any(e["team"] == team or e["member"] == lead.uuid for e in seen))
    check("GET logs: a team admin sees nothing about others", member.uuid not in str(seen) and "org.created" not in ids(seen, "kind"), seen)
    refused("GET logs: a team admin cannot ask for another team", call("GET", f"{path}?team={org.team('far')}", lead), 403)


# ---- Logos ----------------------------------------------------------------------------------------------

def upload(who, data, kind="image/png", key=lib.NEW_KEY, copy=None):
    return call("POST", "/v1/logos", who, raw=data, key=key, copy=copy, headers={"Content-Type": kind})


def logos():
    org = Org("sorrel")
    member, admin = org.join("mel"), org.join("ana", admin=True)
    first = same_key("upload", lambda key, copy, changed: upload(org.owner, png(900, 600, (9, 9, 9) if changed else (40, 120, 200)), key=key, copy=copy), True)
    check("upload: scaled to at most 512, with an expiry", (first["width"], first["height"]) == (512, 341) and first["expires_at"], first)
    check("upload: shown at this backend", first["logo_url"] == f"{BACKEND}/v1/logos/{first['id']}", first)
    shown = good(call("GET", f"/v1/logos/{first['id']}", copy=1))
    check("GET logo: a PNG, for everybody, from the other copy", shown.raw.startswith(b"\x89PNG") and shown.headers["Content-Type"] == "image/png"
          and struct.unpack(">II", shown.raw[16:24]) == (512, 341), dict(shown.headers))
    check("GET logo: the browser may not guess another type", shown.headers.get("X-Content-Type-Options") == "nosniff")
    refused("GET logo: an unknown one", call("GET", f"/v1/logos/{uuid.uuid4()}"), 404)
    refused("GET logo: an impossible ID", call("GET", "/v1/logos/nothing"), (400, 404, 422))
    for kind, data in (("image/jpeg", JPEG), ("image/webp", WEBP)):
        taken = upload(org.owner, data, kind)
        check(f"upload: {kind} becomes a PNG", taken.status == 200 and good(call("GET", f"/v1/logos/{taken['id']}")).raw.startswith(b"\x89PNG"), taken)
    refused("upload: a GIF", upload(org.owner, GIF, "image/gif"), 415)
    refused("upload: text", upload(org.owner, b"hello", "text/plain"), 415)
    refused("upload: SVG", upload(org.owner, b"<svg xmlns='http://www.w3.org/2000/svg'/>", "image/svg+xml"), 415)
    refused("upload: a GIF that says PNG", upload(org.owner, GIF), 422)
    refused("upload: nothing", upload(org.owner, b""), INVALID)
    refused("upload: half a picture", upload(org.owner, png(300, 300)[:-60]), 422)
    refused("upload: an animated picture", upload(org.owner, png(8, 8, extra=struct.pack(">I", 8) + b"acTL" + struct.pack(">II", 2, 0) + struct.pack(">I", zlib.crc32(b"acTL" + struct.pack(">II", 2, 0))))), 422)
    refused("upload: 4097 pixels wide", upload(org.owner, png(4097, 1)), 422)
    refused("upload: more than four million pixels", upload(org.owner, png(2001, 2000)), 422)
    refused("upload: more than 2 MB", upload(org.owner, png(10, 10) + b"\0" * (2 * 1024 * 1024)), 413)
    refused("upload: a normal member of an organization", upload(member, png(8, 8)), 403)
    refused("upload: no key", upload(org.owner, png(8, 8), key=None), 400)

    path = f"/v1/orgs/{org.id}"
    refused("attach: both a logo and an address", call("PATCH", path, org.owner, {"logo_id": first["id"], "logo_url": "https://x.test/a.png"}), INVALID)
    refused("attach: an unknown logo", call("PATCH", path, org.owner, {"logo_id": str(uuid.uuid4())}), 404)
    refused("attach: the logo ID is a number", call("PATCH", path, org.owner, {"logo_id": 7}), INVALID)
    refused("attach: somebody else's upload", call("PATCH", path, admin, {"logo_id": first["id"]}), 403)
    refused("attach: another organization", call("PATCH", f"/v1/orgs/{nobody_else.stranger.account['org_id']}", nobody_else.stranger, {"logo_id": first["id"]}), 403)
    good(call("PATCH", path, org.owner, {"logo_id": first["id"]}))
    check("attach: the organization shows it", org.view(member, copy=1)["org"]["logo_url"] == first["logo_url"])
    check("attach: Accounts has an address of this backend", near("state")["projections"][org.id]["logo_url"] == first["logo_url"], near("state")["projections"][org.id])
    second = good(upload(admin, png(20, 20)))
    good(call("PATCH", path, admin, {"logo_id": second["id"]}))
    check("attach: a new one replaces it", org.view(member)["org"]["logo_url"] == second["logo_url"] and call("GET", f"/v1/logos/{second['id']}").status == 200)
    old = good(upload(admin, png(21, 21)))
    db.rows("UPDATE organization_logos SET created_at=? WHERE id=?", int(time.time()) - 86401, old["id"])
    refused("attach: a draft older than 24 hours", call("PATCH", path, admin, {"logo_id": old["id"]}), NOT_YOURS)
    founder = carbon("logo")
    draft = good(upload(founder, png(30, 30)))
    made = Org("tansy", founder, logo_id=draft["id"])
    check("create with a logo: shown", made.view(made.owner)["org"]["logo_url"] == draft["logo_url"])

    busy = carbon("busy")
    results = [upload(busy, png(8, 8, (i, 0, 0)), copy=i % 2).status for i in range(20)]
    check("upload: 20 in an hour are taken", results == [200] * 20, results)
    for copy in range(len(COPIES)):
        refused(f"upload: the 21st is refused by copy {copy + 1}", upload(busy, png(8, 8, (99, copy, 0)), copy=copy), 429)
    check("upload: another account is not held back", upload(carbon("calm"), png(8, 8)).status == 200)
    heavy = [carbon("heavy") for _ in range(4)]
    big = png(2000, 2000, bits=16)
    answers = at_once(4, lambda i: upload(heavy[i], big, copy=0))
    states = [getattr(a, "status", a) for a in answers]
    check("upload: four of the largest pictures at once on one copy: each is taken or told to wait", set(states) <= {200, 429, 503} and 200 in states, states)
    check("and the copy still answers", call("GET", "/readyz", copy=0).status == 200)


def saved_links():
    """Logos and photos were saved with older addresses. Those stay in the table and are shown with today's."""
    org = Org("yarrow")
    member = org.join("pia")
    logo = good(upload(org.owner, png(40, 40)))
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_id": logo["id"]}))
    old, new = f"{PAGES}/api/orgs/logos/{logo['id']}", f"{BACKEND}/v1/logos/{logo['id']}"
    photo = str(uuid.uuid4())
    old_photo = f"https://accounts.test/v1/photos/{photo}"
    db.rows("UPDATE organizations SET state=jsonb_set(jsonb_set(state,'{logo_url}',to_jsonb(?::text)),ARRAY['members',?,'pfp_url'],to_jsonb(?::text)) WHERE org_id=?",
            old, member.uuid, old_photo, org.id)

    def in_table():
        state = saved(db, org.id)
        return state["logo_url"], state["members"][member.uuid]["pfp_url"]
    check("the table holds the old addresses", in_table() == (old, old_photo), in_table())
    token = app_session(org.owner, "briefcase")
    answers = {"GET org": org.view(org.owner)["org"], "GET orgs": good(call("GET", "/v1/orgs", org.owner))["organizations"][0],
               "for other apps, me": good(call("GET", "/v1/integrations/briefcase/me", token))["organizations"][0],
               "for other apps, org": good(call("GET", f"/v1/integrations/briefcase/orgs/{org.id}", token))["org"],
               "for other apps, publishing": good(call("GET", "/v1/integrations/briefcase/publishing", token))["organizations"][0]}
    for title, answer in answers.items():
        check(f"logo: {title} shows the address of today", answer["logo_url"] == new, answer)
    invite = org.do(org.owner, "invite", target=carbon("eve").id, handle="eve")["invite"]
    check("logo: the invitation shows the address of today", good(call("GET", f"/v1/invites/{invite}"))["logo_url"] == new)
    shown = org.member(member)["pfp_url"]
    check("photo: the organization shows the address of today", shown.endswith(f"/v1/photos/{photo}") and not shown.startswith("https://accounts.test/"), shown)
    listed = good(call("GET", f"/v1/people?org={org.id}&scope=members", org.owner))
    check("photo: no answer shows the old address", old_photo not in str(listed.json) + str(org.view(org.owner)), listed)
    check("after new saves the table still holds the old addresses", in_table() == (old, old_photo), in_table())
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": "Yarrow Again"}))
    org.do(org.owner, "admin_set", member=member.uuid, admin=True)
    check("also after a new name and a new role", in_table() == (old, old_photo), in_table())
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_url": new}))
    check("also when the shown address is sent back", in_table()[0] == old and org.view(org.owner)["org"]["logo_url"] == new, in_table())
    check("the picture is still there", good(call("GET", f"/v1/logos/{logo['id']}")).raw.startswith(b"\x89PNG"))
    check("Accounts has the address of today", near("state")["projections"][org.id]["logo_url"] == new, near("state")["projections"][org.id])
    replaced = good(upload(org.owner, png(41, 41)))
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_id": replaced["id"]}))
    check("a new logo is saved in the old form too, for older copies", in_table()[0] == f"{PAGES}/api/orgs/logos/{replaced['id']}", in_table())
    near("change", uuid=member.uuid, fields={"pfp_url": "https://pictures.test/new.png"})
    near("event", uuid=member.uuid, kind="account.photo")
    check("a photo that changed is saved with its new address", until(lambda: in_table()[1] == "https://pictures.test/new.png"), in_table())


# ---- People, contacts, reports ------------------------------------------------------------------------------

def people():
    org = Org("sage")
    member, lead = org.join("nils"), org.join("lara")
    team = org.team("ops")
    org.do(org.owner, "team_member_add", team=team, member=lead.uuid)
    asking = org.owner
    rows = good(call("GET", f"/v1/people?org={org.id}&scope=members", asking))
    check("people: the members of an organization", sorted(ids(rows["items"])) == sorted([asking.uuid, member.uuid, lead.uuid])
          and rows["total"] == 3 and rows["contacts_status"] == "disconnected", rows)
    without = good(call("GET", f"/v1/people?org={org.id}&scope=members&exclude_team={team}", asking))
    check("people: without one team", lead.uuid not in ids(without["items"]) and member.uuid in ids(without["items"]))
    without = good(call("GET", f"/v1/people?org={org.id}&scope=members&exclude_owners=true", asking))
    check("people: without owners", asking.uuid not in ids(without["items"]))
    page = good(call("GET", f"/v1/people?org={org.id}&scope=members&limit=2", asking))
    rest = good(call("GET", f"/v1/people?org={org.id}&scope=members&limit=2&offset={page['next_offset']}", asking))
    check("people: page by page", len(page["items"]) == 2 and rest["next_offset"] is None and sorted(ids(page["items"] + rest["items"])) == sorted(ids(rows["items"])))
    invited = carbon("zephyr", display_name="Zephyr Quill", emails=[f"{unique('z')}@example.test"])
    invite = org.do(asking, "invite", target=invited.id, handle="zephyr")["invite"]
    org.do(asking, "invite_resend", invite=invite)
    found = good(call("GET", "/v1/people?q=zehpyr&kind=carbon&personal=true", asking))
    check("people: found with two letters swapped, invited twice", [(p["uuid"], p["sent"]) for p in found["items"]] == [(invited.uuid, 2)], found)
    check("people: the invited one sees what it received", [(p["uuid"], p["received"]) for p in good(call("GET", "/v1/people", invited))["items"]] == [(asking.uuid, 2)])
    check("people: others do not see these counts", all(p["sent"] == p["received"] == 0 for p in good(call("GET", f"/v1/people?org={org.id}", member))["items"]))
    check("people: only Silicons", good(call("GET", f"/v1/people?org={org.id}&scope=members&kind=silicon", asking))["items"] == [])
    for title, query in (("limit 0", "limit=0"), ("limit 201", "limit=201"), ("an unknown kind", "kind=robot"), ("limit as text", "limit=many"),
                         ("members without an organization", "scope=members"), ("a query of 321 characters", "q=" + "a" * 321)):
        check(f"people: {title} is refused", call("GET", f"/v1/people?{query}", asking).status in INVALID, query)
    refused("people: of another organization", call("GET", f"/v1/people?org={nobody_else.stranger.account['org_id']}&scope=members", asking), NOT_YOURS)
    for title, identity in (("ID", member.id), ("UUID", member.uuid), ("personal ID", invited.id)):
        check(f"resolve: by {title}", good(call("GET", f"/v1/people/resolve?id={identity}", asking))["uuid"] in (member.uuid, invited.uuid))
    refused("resolve: nobody", call("GET", "/v1/people/resolve?id=c:nobody-here", asking), 404)
    refused("resolve: no ID", call("GET", "/v1/people/resolve?id=a%20b", asking), INVALID)
    check("resolve: nothing asked", call("GET", "/v1/people/resolve", asking).status in INVALID)
    refused("resolve: an email that is in no contact", call("GET", "/v1/people/resolve?id=nobody@example.test", asking), 404)
    refused("resolve: without contacts an email of somebody is not told", call("GET", f"/v1/people/resolve?id={invited.account['emails'][0]}", asking), 404)


def contacts():
    me, friend, bot = carbon("wren"), carbon("fern"), near("account", kind="silicon", name=unique("helper"))
    check("contacts: not connected at first", good(call("GET", "/v1/contacts/connection", me)).json == {"connected": False})
    check("contacts: an empty list then", (lambda a: (a["connected"], a["items"], a["total"]) == (False, [], 0))(good(call("GET", "/v1/contacts", me))))
    body = {"id": friend.id, "name": "Fern from Design", "trust": 2}
    refused("contacts: saving without a connection", call("POST", "/v1/contacts", me, body), 403, "contacts_not_connected")
    refused("contacts: a photo without a connection", call("GET", f"/v1/contacts/photos/{uuid.uuid4()}", me), 403, "contacts_not_connected")
    refused("contacts/connection: no value", call("POST", "/v1/contacts/connection", me, {}), INVALID)
    refused("contacts/connection: a wrong type", call("POST", "/v1/contacts/connection", me, {"enabled": "yes"}), INVALID)
    refused("contacts/connection: no key", call("POST", "/v1/contacts/connection", me, {"enabled": True}, key=None), 400)
    same_key("contacts/connection", lambda key, copy, changed: call("POST", "/v1/contacts/connection", me, {"enabled": not changed}, key, copy), True)
    check("contacts/connection: saved", good(call("GET", "/v1/contacts/connection", me, copy=1)).json == {"connected": True})
    check("contacts/connection: only for this account", good(call("GET", "/v1/contacts/connection", friend)).json == {"connected": False})
    for title, wrong in (("no ID", {"id": ...}), ("no name", {"name": ...}), ("an empty name", {"name": " "}), ("a name of 201 characters", {"name": "n" * 201}),
                         ("no trust", {"trust": ...}), ("trust 0", {"trust": 0}), ("trust 256", {"trust": 256}), ("trust as text", {"trust": "2"}),
                         ("an impossible ID", {"id": "not an id"})):
        refused(f"contacts: {title}", call("POST", "/v1/contacts", me, {k: v for k, v in {**body, **wrong}.items() if v is not ...}), INVALID)
    refused("contacts: an unknown account", call("POST", "/v1/contacts", me, {**body, "id": "c:nobody-here"}), 404)
    refused("contacts: oneself", call("POST", "/v1/contacts", me, {**body, "id": me.id}), (400, 403, 409, 422))
    first = same_key("contacts", lambda key, copy, changed: call("POST", "/v1/contacts", me, {**body, "trust": 3 if changed else 2}, key, copy), True)
    check("contacts: the saved person", (first["uuid"], first["display_name"], first["trust"]) == (friend.uuid, "Fern from Design", 2), first)
    listed = good(call("GET", "/v1/contacts?q=fern&limit=5", me, copy=1))
    check("contacts: read again through the other copy", [(p["uuid"], p["trust"]) for p in listed["items"]] == [(friend.uuid, 2)] and listed["connected"], listed)
    check("contacts: nobody else sees it", good(call("GET", "/v1/people", friend))["items"] == [])
    picture = png(12, 12)
    photo = near("photo", owner=me.uuid, png=base64.b64encode(picture).decode())["id"]
    near("contact", owner=me.uuid, peer=bot["uuid"], name="Helper", trust=9, email="helper@example.test", photo_id=photo)
    listed = good(call("GET", "/v1/contacts?kind=silicon", me))
    check("contacts: a private picture has a private address", [p["pfp_url"] for p in listed["items"]] == [f"/v1/contacts/photos/{photo}"], listed)
    shown = good(call("GET", f"/v1/contacts/photos/{photo}", me))
    check("contacts/photos: the picture, for this account only", shown.raw == picture and "private" in shown.headers["Cache-Control"], dict(shown.headers))
    good(call("POST", "/v1/contacts/connection", friend, {"enabled": True}))
    refused("contacts/photos: somebody else's", call("GET", f"/v1/contacts/photos/{photo}", friend), NOT_YOURS)
    refused("contacts/photos: an unknown one", call("GET", f"/v1/contacts/photos/{uuid.uuid4()}", me), 404)
    check("contacts/photos: an impossible ID", call("GET", "/v1/contacts/photos/nothing", me).status in (400, 404, 422))
    check("resolve: a saved email", good(call("GET", "/v1/people/resolve?id=helper@example.test", me))["uuid"] == bot["uuid"])
    suggestions = good(call("GET", "/v1/people", me))
    check("people: with saved names, highest trust first", [p["display_name"] for p in suggestions["items"]] == ["Helper", "Fern from Design"]
          and suggestions["contacts_status"] == "connected", suggestions)
    check("people: page limit counts for contacts too", call("GET", "/v1/contacts?limit=0", me).status in INVALID)
    near("contact", owner=me.uuid, peer=friend.uuid, name="Blocked", blocked=True)
    check("people: a blocked contact is not suggested", friend.uuid not in ids(good(call("GET", "/v1/people", me))["items"]))
    near("rule", service="contacts", path=".", status=500, times=10)
    refused("contacts: Contacts is down", call("GET", "/v1/contacts", me), 503, "contacts_unavailable")
    check("people: works without Contacts", good(call("GET", "/v1/people", me))["contacts_status"] == "unavailable")
    near("rules", clear=True)
    good(call("POST", "/v1/contacts/connection", me, {"enabled": False}))
    check("contacts: disconnected", good(call("GET", "/v1/contacts/connection", me)).json == {"connected": False})
    refused("contacts: no picture after that", call("GET", f"/v1/contacts/photos/{photo}", me), 403, "contacts_not_connected")


def reports():
    person = carbon("rae")
    for title, wrong in (("no message", {}), ("an empty message", {"message": ""}), ("a message of 20,001 characters", {"message": "m" * 20001}),
                         ("a wrong type", {"message": 5}), ("a link of 2,049 characters", {"message": "x", "pr": "p" * 2049})):
        refused(f"reports: {title}", call("POST", "/v1/reports", person, wrong), INVALID)
    refused("reports: no key", call("POST", "/v1/reports", person, {"message": "x"}, key=None), 400)
    last, text = near("delivered")["last"], f"The page stays empty {secrets.token_hex(4)}"
    first = same_key("reports", lambda key, copy, changed: call("POST", "/v1/reports", person, {"message": text + "!" * changed, "pr": "https://example.test/pr/1"}, key, copy), True)
    check("reports: queued", first["queued"] is True and first["report_id"], first)

    def mails():
        return [d for d in near("delivered", after=last)["items"] if text in d.get("text", "")]
    until(lambda: len(mails()) >= 3)
    time.sleep(3)
    check("reports: three recipients get one mail each", len(mails()) == 3 and len({tuple(m["to"]) for m in mails()}) == 3, [m["key"] for m in mails()])


# ---- Live views -----------------------------------------------------------------------------------------------

def live_views():
    org = Org("clover")
    member, mate = org.join("max"), org.join("nia")
    path = f"/v1/orgs/{org.id}/events"
    refused("GET events: the owner of another organization", Live(org.id, nobody_else.stranger).answer, NOT_YOURS)
    refused("GET events: an unknown organization", Live(unique("none"), member).answer, 404)
    view = Live(org.id, member, copy=0)
    ready = view.wait("ready")
    check("GET events: ready", view.status == 200 and ready and f'"{member.uuid}"' in ready[1] and "session_id" in ready[1], ready)
    receivers = near("state")["receivers"]
    check("GET events: it has its own receiver at Ting", ready and any(r["id"] in ready[1] for r in receivers), receivers)
    started = time.time()
    org.do(org.owner, "update", name="Clover Two")
    hint = view.wait("refresh", 10, started)
    check("GET events: a change through any copy is seen", hint and hint[1] == "{}", hint and hint[2] - started)
    far, started = org.team("far"), time.time()
    org.do(org.owner, "team_member_add", team=far, member=mate.uuid)
    time.sleep(4)
    check("GET events: a change the member cannot see gives no hint", "refresh" not in view.names(started), view.events)
    check("GET events: the connection is never silent for long", until(lambda: time.time() - view.last_byte < 1, 12, 0.05))
    view.close()
    check("GET events: closing it closes its receiver", until(lambda: not any(r["id"] in ready[1] for r in near("state")["receivers"]), 20))

    tickets = f"{path}/tickets"
    refused("POST tickets: the owner of another organization", call("POST", tickets, nobody_else.stranger, {}), NOT_YOURS)
    refused("POST tickets: an unknown organization", call("POST", f"/v1/orgs/{unique('none')}/events/tickets", member, {}), 404)

    def ticket():
        address = good(call("POST", tickets, member, {}), 201)["url"]
        check("POST tickets: an address of this backend", address.startswith(f"{BACKEND}{path}?ticket="), address)
        return address.removeprefix(BACKEND)
    address = ticket()
    refused("a ticket: from another site", Live(path=address, headers={"Origin": "https://evil.test"}).answer, 401, "invalid_ticket")
    address = ticket()
    refused("a ticket: for another organization", Live(path=address.replace(org.id, nobody_else.stranger.account["org_id"])).answer, 401, "invalid_ticket")
    address = ticket()
    view = Live(path=address, copy=1, headers={"Origin": PAGES})
    check("a ticket: opens a stream on the other copy", view.status == 200 and view.wait("ready"), view.answer)
    refused("a ticket: works once", Live(path=address, copy=0, headers={"Origin": PAGES}).answer, 401, "invalid_ticket")
    view.close()
    address = ticket()
    streams = at_once(4, lambda i: Live(path=address, copy=i % 2))
    check("a ticket: used four times at once on both copies, opens one", sorted(getattr(s, "status", 0) for s in streams) == [200, 401, 401, 401])
    for stream in streams:
        stream.close()
    address = ticket()
    db.rows("UPDATE live_tickets SET expires_at=expires_at-31")
    refused("a ticket: not after 30 seconds", Live(path=address).answer, 401, "invalid_ticket")
    refused("a ticket: a made-up one", Live(path=f"{path}?ticket=made-up").answer, 401, "invalid_ticket")
    check("a ticket: the table does not hold it", address.split("=")[1] not in str(db.rows("SELECT * FROM live_tickets")))


# ---- For other apps ------------------------------------------------------------------------------------------

def other_apps():
    org = Org("laurel")
    member, mate = org.join("kim"), org.join("jo")
    team, hidden = org.team("shop"), org.team("vault")
    org.do(org.owner, "team_member_add", team=team, member=member.uuid)
    app, root = "briefcase", "/v1/integrations/briefcase"
    owner, normal = app_session(org.owner, app), app_session(member, app)
    stranger = app_session(nobody_else.stranger, app)
    one, policy = f"{root}/orgs/{org.id}", {"grants": [{"subject": {"type": "team", "id": team}, "permissions": ["read"]}], "audience": {}}
    calls = [("GET", f"{root}/me", None), ("GET", f"{root}/publishing", None), ("GET", f"{root}/publishers/{org.id}", None),
             ("GET", one, None), ("GET", f"{one}/publishing-policy", None), ("POST", f"{one}/publishing-policy/validate", policy),
             ("POST", f"{one}/actions", {"action": "team_create", "name": "Stolen"})]
    ended = app_session(member, app)
    near("expire", access_token=ended)
    for method, path, body in calls:
        name = f"{method} {path.replace(org.id, '{org}').replace('briefcase', '{app}')}"
        refused(f"{name}: without sign-in", call(method, path, None, body), 401, "authentication_required")
        refused(f"{name}: a session of Organizations", call(method, path, org.owner, body), 401, "app_session_required")
        refused(f"{name}: a session of another app", call(method, path, app_session(org.owner, "write"), body), 401, "app_session_required")
        refused(f"{name}: an ended session", call(method, path, ended, body), 401, "app_session_ended")
        check(f"{name}: may not be kept", call(method, path, None, body).headers.get("Cache-Control") == "no-store")
        if path.startswith(one):
            refused(f"{name}: the owner of another organization", call(method, path, stranger, body), 403)
    mine = good(call("GET", f"{root}/me", normal, copy=1))
    check("me: groups and share targets of this member", mine["account_uuid"] == member.uuid and sorted(mine["groups"]) == sorted([f"organization:{org.id}", f"team:{org.id}/{team}"])
          and hidden not in str(mine.json), mine)
    check("me: the owner can share with every team", hidden in str(good(call("GET", f"{root}/me", owner))["share_targets"]))
    check("me: a personal account has no groups", (lambda a: (a["organizations"], a["groups"], a["share_targets"]) == ([], [], []))(good(call("GET", f"{root}/me", app_session(org.personal, app)))))
    view = good(call("GET", one, normal))
    check("org: filtered for a member", hidden not in str(view.json) and mate.uuid not in ids(view["members"]) and org.owner.uuid in ids(view["members"]), view)
    refused("org: an unknown one", call("GET", f"{root}/orgs/{unique('none')}", owner), 404)
    check("publishers: only the public identity", good(call("GET", f"{root}/publishers/{org.id}", stranger)).json == {"org_id": org.id, "name": "Laurel Studio"})
    refused("publishers: an unknown one", call("GET", f"{root}/publishers/{unique('none')}", owner), 404)
    refused("publishing-policy: a normal member", call("GET", f"{one}/publishing-policy", normal), 403)
    nowhere = f"{root}/orgs/{unique('none')}"
    refused("publishing-policy: an unknown organization", call("GET", f"{nowhere}/publishing-policy", owner), 404)
    refused("validate: an unknown organization", call("POST", f"{nowhere}/publishing-policy/validate", owner, policy), 404)
    refused("actions for apps: an unknown organization", call("POST", f"{nowhere}/actions", owner, {"action": "team_create", "name": "Mine"}), 404)
    check("publishing-policy: an owner", good(call("GET", f"{one}/publishing-policy", owner))["org_id"] == org.id)
    check("validate: a good policy", good(call("POST", f"{one}/publishing-policy/validate", normal, policy)).json == {"valid": True})
    for title, wrong in (("an unknown team", {"grants": [{"subject": {"type": "team", "id": "nothing"}, "permissions": ["read"]}]}),
                         ("somebody who is no member", {"audience": {"exclude": [{"type": "account", "id": str(uuid.uuid4())}]}}),
                         ("permission to create", {"grants": [{"subject": {"type": "team", "id": team}, "permissions": ["create"]}]}),
                         ("an unknown field", {"everything": True}), ("a wrong type", {"grants": "all"})):
        refused(f"validate: {title}", call("POST", f"{one}/publishing-policy/validate", owner, wrong), (400, 403, 404, 422))

    path = f"{one}/actions"
    made = same_key("actions for apps", lambda key, copy, changed: call(
        "POST", path, owner, {"action": "team_create", "name": "Press" + "!" * changed}, key, copy), True, org.id)
    check("actions for apps: saved", "Press" in str(org.view(org.owner, copy=1)["teams"]), made)
    entry = next(e for e in org.logs(org.owner, app=app) if e["kind"] == "team.created")
    check("actions for apps: the log names the app", entry["app"] == app and entry["actor"] == org.owner.uuid, entry)
    key = f"both-{uuid.uuid4()}"
    good(call("POST", path, owner, {"action": "team_create", "name": "Keys"}, key))
    refused("actions for apps: a key counts for the account in every app", org.act(org.owner, "team_create", key=key, name="Other"), 409)
    refused("actions for apps: a normal member", call("POST", path, normal, {"action": "team_create", "name": "Mine"}), 403)
    refused("actions for apps: a wrong name", call("POST", path, owner, {"action": "team_create", "name": ""}), INVALID)
    refused("actions for apps: no key", call("POST", path, owner, {"action": "team_create", "name": "K"}, key=None), 400)
    forbidden = {"silicon_create": {"handle": "spy", "display_name": "Spy"}, "silicon_rotate": {"member": member.uuid}, "silicon_link": {"member": member.uuid, "target_id": "si:x"},
                 "owner_offer": {"member": member.uuid}, "owner_step_down": {}, "vote_start": {"member": member.uuid}, "vote_cast": {"vote": "x", "yes": True},
                 "vote_cancel": {"vote": "x"}, "member_rename": {"member": member.uuid, "handle": "other"}, "leave": {}, "owner_accept": {"offer": "x"}}
    answers = {a: call("POST", path, owner, {"action": a, **fields}).status for a, fields in forbidden.items()}
    check("actions for apps: ownership and credentials stay in Organizations", set(answers.values()) == {403}, answers)
    guest = carbon("app-guest")
    works = {"update": {"name": "Laurel Press"}, "team_update": {"team": team, "description": "New"}, "team_member_add": {"team": team, "member": mate.uuid},
             "team_admin_set": {"team": team, "member": mate.uuid, "admin": True}, "team_member_remove": {"team": team, "member": mate.uuid},
             "admin_set": {"member": mate.uuid, "admin": False}, "member_update": {"member": mate.uuid, "settings": {"excluded_apps": ["calc"]}},
             "invite": {"target": guest.id, "handle": "guest"}, "policy_update": {"scope": "team", "team": team, "settings": {"excluded_apps": ["calc"]}},
             "team_delete": {"team": hidden}}
    answers = {a: call("POST", path, owner, {"action": a, **fields}) for a, fields in works.items()}
    invite = answers["invite"]["invite"]
    answers |= {a: call("POST", path, owner, {"action": a, "invite": invite}) for a in ("invite_resend", "invite_cancel")}
    answers["member_remove"] = call("POST", path, owner, {"action": "member_remove", "member": mate.uuid})
    check("actions for apps: every documented action works", all(a.status == 200 for a in answers.values()), {k: v for k, v in answers.items() if v.status != 200})

    org.do(org.owner, "publishing_policy_update", publishing_policy={"grants": [
        {"subject": {"type": "account", "id": member.uuid}, "resources": ["apps"], "permissions": ["create", "publish"]}]})
    mine = good(call("GET", "/v1/integrations/silicon-apps/publishing", app_session(member, "silicon-apps")))["organizations"]
    check("publishing: what this member may do", [sorted(o["permissions"]["apps"]) for o in mine] == [["create", "publish"]] and mine[0]["permissions"]["cells"] == [], mine)
    secret = near("state")["app_secrets"]

    def service(name, password, uid=member.uuid, path_app=None):
        basic = base64.b64encode(f"{name}:{password}".encode()).decode()
        return call("GET", f"/v1/integrations/{path_app or name}/publishing/accounts/{uid}", headers={"Authorization": f"Basic {basic}"})
    found = good(service("silicon-apps", secret["silicon-apps"]))
    check("publishing/accounts: a platform service rechecks a member", [sorted(o["permissions"]["apps"]) for o in found["organizations"]] == [["create", "publish"]], found)
    check("publishing/accounts: only its own kind", list(found["organizations"][0]["permissions"]) == ["apps"], found)
    path = "/v1/integrations/silicon-apps/publishing/accounts/"
    refused("publishing/accounts: without sign-in", call("GET", path + member.uuid), (401, 403))
    refused("publishing/accounts: an impossible ID", service("silicon-apps", secret["silicon-apps"], uid="nobody"), (400, 403, 404, 422))
    refused("publishing/accounts: a wrong secret", service("silicon-apps", "wrong"), (401, 403))
    refused("publishing/accounts: another app", service("briefcase", secret["briefcase"]), (401, 403))
    refused("publishing/accounts: a service under another name", service("silicon-cells", secret["silicon-cells"], path_app="silicon-apps"), (401, 403))
    refused("publishing/accounts: a person's session", call("GET", f"/v1/integrations/silicon-apps/publishing/accounts/{member.uuid}", app_session(org.owner, "silicon-apps")), (401, 403))
    org.do(org.owner, "member_remove", member=member.uuid)
    check("publishing/accounts: a removed member has nothing", good(service("silicon-apps", secret["silicon-apps"]))["organizations"] == [])


# ---- Losing access -------------------------------------------------------------------------------------------------

def on_every_copy(method, path, who):
    return [call(method, path, who, copy=copy) for copy in range(len(COPIES))]


def losing_access():
    org = Org("reed")
    people = {what: org.join(what) for what in ("removed", "logout", "revoked", "closed", "excluded")}
    stay = org.join("stays")
    path, me = f"/v1/orgs/{org.id}", "/v1/integrations/briefcase"
    views = {what: [Live(org.id, person, copy=c) for c in range(len(COPIES))] for what, person in {**people, "stays": stay}.items()}
    check("every live view is open", all(v.wait("ready") for pair in views.values() for v in pair))
    app = {what: app_session(person, "briefcase") for what, person in people.items()}
    check("every app session works", all(call("GET", f"{me}/orgs/{org.id}", token).status == 200 for token in app.values()))

    started = {}
    started["removed"] = time.time()
    org.do(org.owner, "member_remove", member=people["removed"].uuid)
    for title, answers in (("Organizations", on_every_copy("GET", path, people["removed"])), ("another app", on_every_copy("GET", f"{me}/orgs/{org.id}", app["removed"]))):
        check(f"a removed member: the very next request on both copies is refused, in {title}", all(a.status in (401, 403, 404) for a in answers), answers)
    started["logout"] = time.time()
    good(call("POST", "/v1/auth/logout", people["logout"], {}))
    check("signed out: the very next request on both copies is refused", all(a.status == 401 for a in on_every_copy("GET", path, people["logout"])))
    started["revoked"] = time.time()
    second_session = sign_in(people["revoked"].uuid)
    revoke_at_accounts(people["revoked"].token)
    check("ended at Accounts: the very next request on both copies is refused", all(a.status == 401 for a in on_every_copy("GET", path, people["revoked"])))
    check("ended at Accounts: another sign-in of the same person still works", call("GET", path, second_session).status == 200)
    started["closed"] = time.time()
    near("close", uuid=people["closed"].uuid)
    for title, answers in (("Organizations", on_every_copy("GET", path, people["closed"])), ("another app", on_every_copy("GET", f"{me}/orgs/{org.id}", app["closed"]))):
        check(f"a closed account: the very next request on both copies is refused, in {title}", all(a.status in (401, 403) for a in answers), answers)
    org.do(org.owner, "policy_update", scope="member", member=people["excluded"].uuid, settings={"excluded_apps": ["briefcase"]})
    answers = on_every_copy("GET", f"{me}/orgs/{org.id}", app["excluded"])
    check("an excluded app: the very next request on both copies is refused", all(a.status in (401, 403) for a in answers), answers)
    answers = on_every_copy("GET", f"{me}/me", app["excluded"])
    check("an excluded app: no groups and nothing to share with", all(a.status in (401, 403) or (a["groups"], a["share_targets"]) == ([], []) for a in answers), answers)
    check("an excluded app: Organizations itself stays open", all(a.status == 200 for a in on_every_copy("GET", path, people["excluded"])))
    near("rule", service="accounts", path="/policy$", status=503, times=400)
    token = app_session(stay, "briefcase")
    slow = org.act(org.owner, "policy_update", scope="member", member=stay.uuid, settings={"excluded_apps": ["briefcase"]})
    refused("a policy that Accounts cannot take yet is not called done", slow, 503)
    answers = on_every_copy("GET", f"{me}/orgs/{org.id}", token)
    check("but Organizations follows it at once, on both copies", all(a.status in (401, 403) for a in answers), answers)
    near("rules", clear=True)
    delivered = until(lambda: "briefcase" in near("state")["policies"][stay.uuid]["excluded_apps"], 60)
    check("and Accounts gets it when it is back", delivered)

    for what, begin in started.items():
        for copy, view in enumerate(views[what]):
            end = view.wait("closed", max(1, begin + 25 - time.time()))
            check(f"{what}: the live view on copy {copy + 1} ends within the promised 20 seconds", end and end[2] - begin <= 21,
                  end and f"{end[2] - begin:.1f} s" or view.names())
            print(f"        after {end[2] - begin:.1f} s" if end else "        never", flush=True)
            check(f"{what}: nothing more comes on copy {copy + 1}", until(lambda: view.ended, 5), view.names())
    check("the others keep their live views", not any(v.ended or v.wait("closed", 0) for what in ("stays", "excluded") for v in views[what]))
    for pair in views.values():
        for view in pair:
            view.close()


def revoke_at_accounts(token):
    """Signing out somewhere else: Accounts ends the session, Organizations is not asked."""
    basic = base64.b64encode(f"{APP}:{near('state')['app_secrets'][APP]}".encode()).decode()
    connection = http.client.HTTPConnection(lib.NEIGHBOURS, 9000, timeout=10)
    connection.request("POST", "/v1/oauth/revoke", urllib.parse.urlencode({"token": token}),
                       {"Authorization": f"Basic {basic}", "Content-Type": "application/x-www-form-urlencoded"})
    assert connection.getresponse().status == 200


# ---- What people must not see -------------------------------------------------------------------------------------------

def privacy():
    org, (a, b, c, target) = four_owners("thyme")
    lead_team = org.team("legal")
    member, mate, far = org.join("may"), org.join("tom"), org.join("far")
    shared = org.team("club")
    for person in (member, mate):
        org.do(a, "team_member_add", team=shared, member=person.uuid)
    org.do(a, "team_member_add", team=lead_team, member=far.uuid)
    org.do(a, "member_update", member=mate.uuid, settings={"extra_apps": ["write"]})
    org.do(a, "invite", target=f"{unique('secret')}@example.test", handle="secret")
    view = org.view(member)
    seen = str(view)
    check("a member sees owners, itself and its teams", {a.uuid, member.uuid, mate.uuid} <= set(ids(view["members"])) and shared in ids(view["teams"], "id"))
    check("but no other members, teams or invitations", far.uuid not in seen and lead_team not in seen and "secret" not in seen, view)
    check("nor another member's app settings", next(m for m in view["members"] if m["uuid"] == mate.uuid)["settings"].get("extra_apps", []) == [])
    check("nobody's email", "@example.test" not in seen + str(good(call("GET", f"/v1/people?org={org.id}&scope=members", member)).json)
          and "@example.test" not in str([m for m in org.view(a)["members"]]))
    listed = good(call("GET", f"/v1/people?org={org.id}&scope=members", member))
    check("the people search shows no more than the organization", set(ids(listed["items"])) == set(ids(view["members"])), listed)
    outside = call("GET", f"/v1/orgs/{org.id}", nobody_else.stranger)
    check("a refusal tells an outsider nothing about the organization", "Thyme" not in str(outside.json) and a.uuid not in str(outside.json), outside)

    # An open vote about an owner. This owner must not learn of it.
    app = app_session(target, "briefcase")
    lib.settled(db)
    before = {"org": org.view(target), "logs": org.logs(target)}
    middle = before["logs"][len(before["logs"]) // 2]["id"]
    queries = [q + f for q in ("", "order=desc", "limit=1", "order=desc&limit=1", f"after={middle}", f"order=desc&before={middle}", "limit=2", "format=csv")
               for f in ("", "&kind=vote", "&kind=org", f"&member={target.uuid}", "&from=0")]

    def reads(who, inside, copy):
        """All that somebody reads of this organization: its data, here and in another app, and each page of the log."""
        pages = {q: good(call("GET", f"/v1/orgs/{org.id}/logs?{q}", who, copy=copy)).raw for q in queries}
        return {**pages, "org": org.view(who, copy=copy), "app": good(call("GET", f"/v1/integrations/briefcase/orgs/{org.id}", inside, copy=copy)).json}

    def same(name):
        entries = before["logs"]
        for copy in range(len(COPIES)):
            now = reads(target, app, copy)
            new = [e for e in org.logs(target, copy=copy) if e not in entries]
            check(f"open vote, copy {copy + 1}: the target reads the same as before, {name}", now == usual,
                  f"new in the log: {[(e['kind'], e['occurred_at']) for e in new]}, different: {[k for k in usual if now[k] != usual[k]]}")
    usual = reads(target, app, 0)
    time.sleep(6)
    same("while there is no vote yet")
    streams = [Live(org.id, target, copy=c) for c in range(len(COPIES))]
    witness = Live(org.id, b, copy=0)
    check("live views are open", all(s.wait("ready") for s in [*streams, witness]))
    check("Accounts events are settled before the hidden vote", lib.settled(db))
    lib.quiet(db)
    last, started = near("delivered")["last"], time.time()
    vote = org.do(a, "vote_start", member=target.uuid, also_remove=True)["vote"]
    check("the voters get a hint", witness.wait("refresh", 10, started))
    same("after its start")
    newest = good(call("GET", f"/v1/orgs/{org.id}/logs?order=desc&limit=1", b))
    check("open vote: the other owners read it in the log", ids(newest["events"], "kind") == ["vote.started"] and vote in str(org.view(b)["votes"]), newest)
    for copy in range(len(COPIES)):
        now = org.view(target, copy=copy)
        check(f"open vote, copy {copy + 1}: not in the organization", vote not in str(now) and now["votes"] == before["org"]["votes"])
        page = good(call("GET", f"/v1/orgs/{org.id}/logs", target, copy=copy))
        check(f"open vote, copy {copy + 1}: not in the log", vote not in str(page.json) and "vote.started" not in ids(page["events"], "kind"))
        export = good(call("GET", f"/v1/orgs/{org.id}/logs?format=csv", target, copy=copy))
        check(f"open vote, copy {copy + 1}: not in the exported log", vote not in export.raw.decode() and "vote." not in export.raw.decode())
        inside = good(call("GET", f"/v1/integrations/briefcase/orgs/{org.id}", app, copy=copy))
        check(f"open vote, copy {copy + 1}: not in other apps", vote not in str(inside.json) and inside["votes"] == before["org"]["votes"])
    for title, query in (("by kind", "kind=vote"), ("by member", f"member={a.uuid}"), ("newest first", "order=desc")):
        check(f"open vote: not in the log {title}", vote not in str(good(call("GET", f"/v1/orgs/{org.id}/logs?{query}", target)).json))
    for title, fields in (("vote_cast", {"yes": False}), ("vote_cancel", {})):
        real, made_up = org.act(target, title, vote=vote, **fields), org.act(target, title, vote=str(uuid.uuid4()), **fields)
        check(f"open vote: {title} answers the target as if there were none", real.status == 404 and real.json == made_up.json, (real, made_up))
    org.do(b, "vote_cast", vote=vote, yes=True)
    check("open vote: a cast vote is not in the target's log", vote not in str(org.logs(target)))
    same("after a cast vote")
    time.sleep(max(0, started + 23 - time.time()))
    check("open vote: no hint reaches the target's live views, also not after 20 seconds", not any(s.names(started) for s in streams), [s.names(started) for s in streams])
    told = [d for d in near("delivered", after=last)["items"] if d.get("to_uuid") == target.uuid or any(e in d.get("to", []) for e in target.account["emails"] + target.personal.account["emails"])]
    check("open vote: nothing is sent to the target", told == [], told)
    check("open vote: the voters are told", {d["to_uuid"] for d in near("delivered", after=last)["items"] if vote in str(d)} >= {b.uuid, c.uuid})
    unknown = org.view(member)
    check("open vote: normal members do not see it", vote not in str(unknown))
    org.do(c, "vote_cast", vote=vote, yes=True)
    check("when it passed, the removed owner is out", org.member(target) is None and all(s.wait("closed", 22) for s in streams))
    for stream in [*streams, witness]:
        stream.close()

    # Once a vote has ended, its target reads all of it.
    org, (a, b, c, target) = four_owners("sorrel")
    version = org.view(target)["org"]["version"]
    vote = org.do(a, "vote_start", member=target.uuid)["vote"]
    org.do(b, "vote_cast", vote=vote, yes=False)
    entries = [e["kind"] for e in org.logs(target) if e["data"].get("vote") == vote]
    check("an ended vote is in the target's log, with its start, its votes and its end", entries == ["vote.started", "vote.cast", "vote.failed"], entries)
    now = org.view(target)
    check("and in the organization, whose version counts it", [v["id"] for v in now["votes"]] == [vote] and now["org"]["version"] > version, now["org"])


# ---- Messages that are waiting --------------------------------------------------------------------------------------------

def queue():
    org = Org("fennel")
    member = org.join("sue")

    def row(prefix):
        return db.rows("SELECT event_key,status,attempts,last_error FROM outbox WHERE org_id=? AND kind=? ORDER BY id DESC LIMIT 1", org.id, prefix)[0]

    def sent(key):
        return [d for d in near("delivered")["items"] if key in (d["key"] or "")]

    def outcome(title, change):
        change()
        item = row("notification")
        done = until(lambda: db.one("SELECT status FROM outbox WHERE event_key=?", item["event_key"]) == "sent", 45)
        now = db.rows("SELECT status,attempts,last_error FROM outbox WHERE event_key=?", item["event_key"])[0]
        time.sleep(3)
        parts = sent(item["event_key"])
        check(f"{title}: it arrives", done, now)
        check(f"{title}: once by mail and once by Ting", sorted(p["by"] for p in parts) == ["mail", "ting"], [(p["by"], p["key"]) for p in parts])
        near("rules", clear=True)
        return now
    turn = [False]

    def change():
        turn[0] = not turn[0]
        org.do(org.owner, "admin_set", member=member.uuid, admin=turn[0])
    change()
    early = row("notification")["event_key"]
    until(lambda: sent(early), 20)
    time.sleep(3)
    check("a notification for somebody who never opened Organizations: the mail goes out once, Ting waits",
          [p["by"] for p in sent(early)] == ["mail"] and row("notification")["status"] == "pending", (sent(early), row("notification")))
    good(call("GET", f"/v1/orgs/{org.id}", member))
    until(lambda: len(sent(early)) > 1, 20)
    time.sleep(3)
    check("and Ting gets it, once, when the person opens it", sorted(p["by"] for p in sent(early)) == ["mail", "ting"], [(p["by"], p["key"]) for p in sent(early)])
    outcome("a notification", change)
    near("rule", service="accounts", path="/mail$", status=503, times=4)
    now = outcome("a mail that Accounts refuses at first", change)
    check("a mail that Accounts refuses at first: it was tried again later", int(now["attempts"]) >= 1, now)
    near("rule", service="accounts", path="/mail$", lose=True, times=1)
    outcome("a mail whose answer is lost", change)
    near("rule", service="ting", path="/v1/tings$", status=500, times=4)
    now = outcome("Ting fails at first", change)
    check("Ting fails at first: it was tried again later", int(now["attempts"]) >= 1, now)
    near("rule", service="ting", path="/v1/tings$", lose=True, times=1)
    outcome("Ting's answer is lost", change)
    near("rule", service="accounts", path="/mail$", delay=5, times=1)
    outcome("Accounts takes 5 seconds, while the other copy looks for work", change)

    last = near("received")["last"]
    names = [unique("burst") for _ in range(12)]
    answers = at_once(12, lambda i: org.act(org.owner, "invite", copy=i % 2, target=f"{names[i]}@example.test", handle=names[i]))
    check("twelve invitations at once through both copies", [getattr(a, "status", a) for a in answers] == [200] * 12, answers)

    def mails():
        return [d for d in near("delivered")["items"] if any(f"{name}@example.test" in d.get("to", []) for name in names)]
    until(lambda: len(mails()) >= 12, 40)
    time.sleep(4)
    invite_mail_keys = {m["key"] for m in mails()}
    check("each of the twelve mails is sent once", len(mails()) == 12 and len(invite_mail_keys) == 12, len(mails()))
    again = [c for c in received("accounts", "/mail", last) if c["replayed"] and c["key"] in invite_mail_keys]
    check("and no copy sent one a second time", again == [], again)
    check("at the end nothing is waiting that could be sent", lib.quiet(db), lib.waiting(db))
    check("nothing was sent twice in all tests", (lambda keys: len(keys) == len(set(keys)))([(d["by"], d["key"]) for d in near("delivered")["items"] if d["key"]]))


def busy():
    """More changes at once on one copy than it has database connections, while Accounts is slow."""
    founders = [carbon("many") for _ in range(10)]
    org = Org("calm")
    near("rule", service="accounts", path="/organizations/many-[^/]+/accounts$", method="POST", delay=3, times=10)
    reads, running = [], [True]

    def read():
        while running[0]:
            begin = time.time()
            statuses = [call("GET", p, w, copy=0).status for p, w in ((f"/v1/orgs/{org.id}", org.owner), ("/readyz", None))]
            reads.append((round(time.time() - begin, 2), statuses))
            time.sleep(0.1)
    reader = threading.Thread(target=read)
    reader.start()
    bodies = [{"org_id": unique("many"), "name": "Many", "handle": "many"} for _ in founders]
    keys, started = [str(uuid.uuid4()) for _ in founders], time.time()
    answers = at_once(10, lambda i: call("POST", "/v1/orgs", founders[i], bodies[i], keys[i], copy=0))
    took = time.time() - started
    running[0] = False
    reader.join()
    states = [(getattr(a, "status", a), getattr(a, "code", None)) for a in answers]
    print(f"        {[s for s, _ in states]} after {took:.0f} s, slowest read {max(r[0] for r in reads):.2f} s")
    check("ten changes at once on one copy: each is done, or told to come back", set(states) <= {(200, None), (503, "server_busy")}, states)
    check("the copy stays ready and answers readers meanwhile", all(s == [200, 200] for _, s in reads) and max(r[0] for r in reads) < 3, reads[:5])
    again = [call("POST", "/v1/orgs", founders[i], bodies[i], keys[i]) for i in range(10)]
    check("after coming back with the same key every one is done once", [a.status for a in again] == [200] * 10
          and all(len([x for x in near("state")["accounts"].values() if x["org_id"] == b["org_id"]]) == 1 for b in bodies), again)


def every_call():
    listed, apps = lib.templates()
    lib.templates.known = listed + apps
    check(f"the API describes {len(listed)} calls, and {len(apps)} more are for other apps", len(listed) >= 32)
    for method, path in listed + apps:
        got = lib.requests_to(method, path)
        check(f"{method} {path}: worked at least once ({len(got)} requests)", any(s in (200, 201) for s in got), sorted(set(got)))
    errors = [(m, p, s) for m, p, s in lib.SEEN if s == 500]
    check("no request was answered with an internal error (500)", not errors, errors[:12])


PARTS = {"public": public, "sign_ins": sign_ins, "teams": teams_and_members, "who_may_call": who_may_call, "creating": creating, "organization": organization,
         "silicons": silicons, "ownership": ownership, "invitations": invitations, "votes": votes, "logs": logs, "logos": logos,
         "saved_links": saved_links, "people": people, "contacts": contacts, "reports": reports, "live": live_views,
         "other_apps": other_apps, "losing_access": losing_access, "privacy": privacy, "queue": queue, "busy": busy}


def main():
    wanted = sys.argv[1:] or [*PARTS, "every_call"]
    lib.wait_until_ready()
    until(lambda: near("state")["types"], 30)
    if "teams" not in wanted:
        nobody_else.stranger = Org("elsewhere").owner
    for name in wanted:
        RESULT.run(name.replace("_", " "), {**PARTS, "every_call": every_call}[name])
        near("rules", clear=True)
    print(f"\n{len(lib.SEEN)} requests to {len(COPIES)} copies")
    return RESULT.finish("API test")


if __name__ == "__main__":
    sys.exit(main())
