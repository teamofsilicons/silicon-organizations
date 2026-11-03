#!/usr/bin/env python3
"""Exercise logo upload/attachment boundaries on the isolated local dev stack."""
import importlib.util
import json
from pathlib import Path
import struct
import subprocess
import urllib.error
import urllib.request
import uuid
import zlib

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("acceptance", ROOT / "scripts/acceptance-api.py")
api = importlib.util.module_from_spec(spec)
spec.loader.exec_module(api)
CHECKS = []


def sql(statement):
    """Inspect only this test's synthetic local fixtures, never credentials."""
    return subprocess.check_output([
        "/opt/homebrew/opt/postgresql@16/bin/psql", "-h", "127.0.0.1", "-p", "5548",
        "-U", "postgres", "-d", "organizations", "-Atc", statement,
    ], text=True).strip()


def check(name, okay):
    assert okay, name
    CHECKS.append({"check": name, "passed": True})
    print("PASS", name, flush=True)


def chunk(kind, body):
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))


def png(width=900, height=600, animated=False):
    header = chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    pixels = zlib.compress((b"\0" + b"\x30\x60\xa0\xff" * width) * height)
    animation = chunk(b"acTL", struct.pack(">II", 2, 0)) + chunk(b"fcTL", struct.pack(">IIIIIHHBB", 0, width, height, 0, 0, 1, 10, 0, 0)) if animated else b""
    second = chunk(b"fcTL", struct.pack(">IIIIIHHBB", 1, width, height, 0, 0, 1, 10, 0, 0)) + chunk(b"fdAT", struct.pack(">I", 2) + pixels) if animated else b""
    return b"\x89PNG\r\n\x1a\n" + header + animation + chunk(b"tEXt", b"Comment\0synthetic-private-metadata") + chunk(b"IDAT", pixels) + second + chunk(b"IEND", b"")


def raw(path, data=None, token=None, key=None, content_type="image/png"):
    headers = {}
    if token:
        headers["Authorization"] = "Bearer " + token
    if data is not None:
        headers["Content-Type"] = content_type
        headers["Idempotency-Key"] = key or str(uuid.uuid4())
    request = urllib.request.Request(api.O + path, data=data, headers=headers)
    try:
        response = urllib.request.urlopen(request, timeout=30)
    except urllib.error.HTTPError as error:
        response = error
    data = response.read()
    return response.code, dict(response.headers), json.loads(data) if "json" in response.headers.get("Content-Type", "") else data


def run():
    first_party = api.login_carbon("orgs-fixture@example.test")["access_token"]
    personal = api.app_login(first_party)["access_token"]
    image = png()
    check("anonymous upload is rejected", raw("/v1/logos", image)[0] == 401)
    checks = [
        ("SVG rejected", b"<svg onload='alert(1)'/>", "image/svg+xml", 415),
        ("HTML disguised as PNG rejected", b"<html>bad</html>", "image/png", 422),
        ("MIME mismatch rejected", image, "image/jpeg", 422),
        ("animated PNG rejected", png(10, 10, True), "image/png", 422),
        ("body above 2 MB rejected", b"x" * (2 * 1024 * 1024 + 1), "image/png", 413),
        ("dimension above 4096 rejected before decode", png(5000, 1), "image/png", 422),
        ("pixel count above 4 million rejected before decode", png(3000, 2000), "image/png", 422),
    ]
    for name, body, kind, expected in checks:
        check(name, raw("/v1/logos", body, personal, content_type=kind)[0] == expected)
    key = str(uuid.uuid4())
    status, _, uploaded = raw("/v1/logos", image, personal, key)
    check("valid PNG uploads and is scaled to 512 pixels", status == 200 and uploaded["width"] == 512 and uploaded["height"] == 341)
    same = raw("/v1/logos", image, personal, key)
    check("same upload key returns original image", same[0] == 200 and same[2]["id"] == uploaded["id"])
    check("same key with different image is rejected", raw("/v1/logos", png(50, 50), personal, key)[0] == 409)
    status, headers, stored = raw("/v1/logos/" + uploaded["id"])
    check("public media serves sanitized PNG with nosniff", status == 200 and headers["content-type"] == "image/png" and headers["x-content-type-options"] == "nosniff" and stored.startswith(b"\x89PNG"))
    check("original image metadata is stripped", b"synthetic-private-metadata" not in stored)
    org = "qa-logo-" + uuid.uuid4().hex[:8]
    creation_key = str(uuid.uuid4())
    body = {"org_id": org, "name": "Logo boundary acceptance", "handle": "founder", "logo_id": uploaded["id"]}
    created = api.ok(api.O, "/v1/orgs", body, personal, creation_key)
    check("creation attaches owned uploaded logo", created["org"]["logo_url"] == uploaded["logo_url"])
    check("creation status confirms original operation completed", api.ok(api.O, "/v1/creations/status?key=" + creation_key, token=personal) == {"status": "complete", "org_id": org})
    check("creation replay returns original work identity", api.ok(api.O, "/v1/orgs", body, personal, creation_key)["work_account"]["uuid"] == created["work_account"]["uuid"])
    owner = api.app_login(first_party, created["work_account"]["uuid"])["access_token"]
    second_org = "qa-logo-" + uuid.uuid4().hex[:8]
    status, _ = api.request(api.O, "/v1/orgs", {**body, "org_id": second_org}, personal)
    check("another organization cannot claim an attached logo", status == 403)
    check("invalid attachment does not reserve an org ID", api.ok(api.O, "/v1/orgs/availability/" + second_org)["available"] is True)
    draft = raw("/v1/logos", image, personal)[2]
    status, _ = api.request(api.O, f"/v1/orgs/{org}/actions", {"action": "update", "logo_id": draft["id"]}, owner)
    check("another identity cannot attach a private draft", status == 403)
    check("creation status does not reveal another actor's request", api.ok(api.O, "/v1/creations/status?key=" + creation_key, token=owner) == {"status": "none"})
    replacement = raw("/v1/logos", png(40, 30), owner)[2]
    bot = api.action(org, owner, "silicon_create", handle="member", display_name="Logo test member")
    first_bot = api.ok(api.A, "/v1/silicons/login", {"id": bot["account"]["id"], "stk": bot["stk"]})
    member = api.app_login(first_bot["access_token"])["access_token"]
    check("regular member cannot upload logo", raw("/v1/logos", image, member)[0] == 403)
    check("regular member cannot change org logo", api.request(api.O, f"/v1/orgs/{org}/actions", {"action": "update", "logo_id": replacement["id"]}, member)[0] == 403)
    before = sql(f"SELECT jsonb_build_array(state->'name',state->'logo_url',state->'version') FROM organizations WHERE org_id='{org}'")
    reservation_count = sql(f"SELECT count(*) FROM organization_logo_reservations WHERE logo_id='{uploaded['id']}'")
    denied_key = str(uuid.uuid4())
    status, _ = api.request(api.O, f"/v1/orgs/{org}/actions", {"action": "update", "logo_id": uploaded["id"]}, member, denied_key)
    check("regular member cannot reuse the same organization's attached logo", status == 403)
    check("denied attached-logo update creates no operation or reservation", sql(f"SELECT count(*) FROM operations WHERE key='{denied_key}'") == "0" and sql(f"SELECT count(*) FROM organization_logo_reservations WHERE logo_id='{uploaded['id']}'") == reservation_count)
    check("denied attached-logo update preserves org and media", sql(f"SELECT jsonb_build_array(state->'name',state->'logo_url',state->'version') FROM organizations WHERE org_id='{org}'") == before and raw("/v1/logos/" + uploaded["id"])[0] == 200)
    invalid_key = str(uuid.uuid4())
    status, _ = api.request(api.O, f"/v1/orgs/{org}/actions", {"action": "update", "name": "", "logo_id": replacement["id"]}, owner, invalid_key)
    check("authorized invalid update is rejected before pinning a draft", status == 400 and sql(f"SELECT count(*) FROM organization_logo_reservations WHERE logo_id='{replacement['id']}'") == "0")
    invalid_op = sql(f"SELECT operation_id FROM operations WHERE key='{invalid_key}'")
    check("invalid update creates no org, audit or outbox side effects", sql(f"SELECT jsonb_build_array(state->'name',state->'logo_url',state->'version') FROM organizations WHERE org_id='{org}'") == before and sql(f"SELECT count(*) FROM organization_logos WHERE id='{replacement['id']}' AND org_id IS NULL") == "1" and sql(f"SELECT (SELECT count(*) FROM audit_events WHERE event_key LIKE '{invalid_op}:%')+(SELECT count(*) FROM outbox WHERE event_key LIKE '{invalid_op}:%')+(SELECT count(*) FROM organization_reservations WHERE operation_id='{invalid_op}')") == "0")
    updated = api.action(org, owner, "update", logo_id=replacement["id"])
    check("admin can replace logo", updated["org"]["logo_url"] == replacement["logo_url"])
    check("replaced image is no longer served", raw("/v1/logos/" + uploaded["id"])[0] == 404)
    removed = api.action(org, owner, "update", logo_url=None)
    check("admin can remove logo", removed["org"]["logo_url"] is None and raw("/v1/logos/" + replacement["id"])[0] == 404)
    summary = {"org_id": org, "checks": CHECKS, "scope": "Synthetic local Accounts and Organizations HTTP APIs"}
    (ROOT / ".dev/acceptance-logo-results.json").write_text(json.dumps(summary, indent=2) + "\n")
    print("Completed", len(CHECKS), "logo API checks")


if __name__ == "__main__":
    run()
