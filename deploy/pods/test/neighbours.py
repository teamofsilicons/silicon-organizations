#!/usr/bin/env python3
"""Stand-ins for Accounts, Ting, Contacts and Apps. Only for the tests in this folder.

They answer as the real services answer the calls that Organizations makes, and refuse what those
refuse: a wrong app or secret, an ended session, a reused key with other input, an old version, an
unknown notification type, a receiver that is gone. They keep everything in memory and write down
every call they receive, so that a test can say how often something was really sent.

Accounts 9000, Ting 9001, Contacts 9002, Apps 9003. The tests steer them on 9009.
"""
import base64
import hashlib
import hmac
import http.server
import json
import os
import re
import secrets
import select
import socket
import struct
import threading
import time
import urllib.parse
import uuid
from datetime import datetime, timedelta, timezone

ORGANIZATIONS = "silicon-organizations"
FIRST_PARTY = "silicon-accounts"
PAGES = os.environ.get("ORGANIZATIONS_PAGES", "https://organizations.test")
ACCOUNTS_PAGES = "https://accounts.test"
APPS = {ORGANIZATIONS: os.environ["ORGANIZATIONS_APP_SECRET"]}
for _app in ("silicon-apps", "silicon-interfaces", "silicon-cells", "briefcase", "write", "ting", "silicon-contacts"):
    APPS[_app] = "sa_app_" + secrets.token_urlsafe(24)
ACCESS_SECONDS = 1800

LOCK = threading.RLock()
ACCOUNTS, LINKS, FAMILIES, ACCESS, REFRESH, SLTS, CODES, PROOFS = {}, {}, {}, {}, {}, {}, {}, {}
PROJECTIONS, POLICIES, INVITATIONS, RECEIPTS = {}, {}, {}, {}
EVENTS, RECEIVED, DELIVERED, RULES = [], [], [], []
FEED = {"acked": None, "stream": 0}  # how far the receiver of the events is, and which stream it has
TYPES, GRANTS, TING_KEYS, RECEIVERS = {}, set(), {}, {}
BOOKS, PHOTOS = {}, {}


class Refused(Exception):
    def __init__(self, status, code, message="The stand-in refuses this."):
        super().__init__(code)
        self.status, self.code, self.message = status, code, message


class OAuthRefused(Refused):
    pass


def stamp(at=None):
    at = at or datetime.now(timezone.utc)
    return at.strftime("%Y-%m-%dT%H:%M:%S.") + f"{at.microsecond // 1000:03d}Z"


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def text(body, name):
    value = body.get(name) if isinstance(body, dict) else None
    if not isinstance(value, str) or not value.strip():
        raise Refused(422, "missing_field", f"'{name}' must be a nonempty string.")
    return value


# ---- Accounts: who somebody is ----------------------------------------------------------------

def new_account(kind, name, display_name, org=None, emails=(), pfp_url=None):
    if kind not in ("carbon", "silicon"):
        raise Refused(422, "invalid_kind")
    prefix = "c:" if kind == "carbon" else "si:"
    identity = f"{prefix}{name}.{org}" if org else prefix + name
    if any(a["id"] == identity and a["status"] == "active" for a in ACCOUNTS.values()):
        raise Refused(409, "work_handle_taken")
    account = {"uuid": str(uuid.uuid4()), "id": identity, "kind": kind, "display_name": display_name,
               "pfp_url": pfp_url or f"https://pictures.test/{secrets.token_hex(4)}.png", "status": "active",
               "timezone": "Asia/Kolkata", "org_id": org, "emails": [e.lower() for e in emails]}
    ACCOUNTS[account["uuid"]] = account
    return account


def summary(account):
    return {k: account[k] for k in ("uuid", "id", "kind", "display_name", "pfp_url", "status")}


def organization_of(account):
    projection = PROJECTIONS.get(account["org_id"])
    return projection and {k: projection[k] for k in ("org_id", "name", "logo_url")}


def account_value(account):
    return {**summary(account), "org_id": account["org_id"], "org": organization_of(account),
            "timezone": account["timezone"]}


def find(identity):
    if identity in ACCOUNTS:
        return ACCOUNTS[identity]
    return next((a for a in ACCOUNTS.values() if a["id"] == identity.strip().lower() and a["status"] == "active"), None)


def main_of(account_uuid):
    return LINKS.get(account_uuid, account_uuid)


def group_of(account_uuid):
    main = main_of(account_uuid)
    return [a for a in ACCOUNTS.values() if a["status"] == "active" and main_of(a["uuid"]) == main]


def link(first, second):
    a, b = ACCOUNTS[first], ACCOUNTS[second]
    if a["kind"] != b["kind"] or "deleted" in (a["status"], b["status"]):
        raise Refused(403, "account_link_kind")
    group = group_of(first) + [x for x in group_of(second) if main_of(x["uuid"]) != main_of(first)]
    personal = [x["uuid"] for x in group if not x["org_id"]]
    if len(personal) > 1:
        raise Refused(409, "personal_account_already_linked")
    main = personal[0] if personal else main_of(first)
    for account in group:
        LINKS[account["uuid"]] = main


def owner_of_email(email):
    return next((a for a in ACCOUNTS.values() if a["status"] == "active" and email.lower() in a["emails"]), None)


def record(account, kind, actor=None, app=None, details=None):
    if not account["org_id"]:
        return
    # As the real one: it never names a personal account, or one of another organization.
    if actor and ACCOUNTS.get(actor, {}).get("org_id") != account["org_id"]:
        actor = None
    EVENTS.append({"cursor": len(EVENTS) + 1, "event_id": str(uuid.uuid4()), "org_id": account["org_id"],
                   "account_uuid": account["uuid"], "actor_id": actor or account["uuid"], "app_id": app, "kind": kind,
                   "details": details or {}, "occurred_at": stamp()})


def allowed(account, app):
    if app in (FIRST_PARTY, ORGANIZATIONS) or not account["org_id"]:
        return True
    policy = POLICIES.get(account["uuid"])
    if not policy or app in policy.get("excluded_apps", []):
        return False
    if app in policy.get("extra_apps", []):
        return True
    listed = app in policy.get("apps", [])
    return {"everywhere": True, "only": listed, "except": not listed}.get(policy["mode"], False)


def end_sessions(account_uuid, reason, app=None):
    for family in FAMILIES.values():
        if family["uuid"] == account_uuid and app in (None, family["app"]):
            family["ended"] = family["ended"] or reason


def close_account(account):
    if account["status"] == "deleted":
        return
    account["status"] = "deleted"
    end_sessions(account["uuid"], "account_deleted")
    LINKS.pop(account["uuid"], None)


# ---- Accounts: sign-ins and proofs --------------------------------------------------------------

def session(account, app):
    if account["status"] != "active":
        raise OAuthRefused(400, "invalid_grant", "This account is not active.")
    if not allowed(account, app):
        raise Refused(403, "organization_app_not_allowed")
    family = {"id": str(uuid.uuid4()), "uuid": account["uuid"], "app": app, "ended": None}
    FAMILIES[family["id"]] = family
    return tokens(family)


def tokens(family):
    account = ACCOUNTS[family["uuid"]]
    access, refresh = "eyJ" + secrets.token_urlsafe(48), "sart_" + secrets.token_urlsafe(32)
    ACCESS[access] = {"family": family, "until": time.time() + ACCESS_SECONDS}
    REFRESH[refresh] = {"family": family, "used": False}
    member = f"{family['app']}:{account['uuid']}"
    return {"access_token": access, "token_type": "Bearer", "expires_in": ACCESS_SECONDS, "refresh_token": refresh,
            "scope": "profile email", "membership_id": member,
            "account": {**summary(account), "membership_id": member, "version": 1}}


def verify_access(token, audience=None):
    known = ACCESS.get(token)
    if not known or known["until"] <= time.time():
        raise Refused(401, "invalid_token", "The access token is not valid.")
    family = known["family"]
    if audience and family["app"] != audience:
        raise Refused(401, "token_wrong_audience", "This access token was issued to another app.")
    if family["ended"]:
        raise Refused(401, "token_revoked", "The sign-in behind this access token was revoked.")
    account = ACCOUNTS[family["uuid"]]
    if account["status"] != "active":
        raise Refused(401, "account_not_active", "This account is no longer active.")
    return account, family


def issue_proof(issuer, body, user=None):
    if not isinstance(body.get("scopes"), list) or not body["scopes"]:
        raise Refused(422, "invalid_scopes")
    receiver = text(body, "receiving_app")
    if receiver not in APPS:
        raise Refused(422, "unknown_receiving_app")
    if user and not allowed(user, receiver):
        raise Refused(403, "organization_app_not_allowed", "The organization does not allow the receiving app.")
    token = ("sauv_" if user else "saav_") + secrets.token_urlsafe(24)
    seconds = body.get("access_ttl_seconds") or 300
    PROOFS[token] = {"kind": "user_verification" if user else "app_verification", "issuer": issuer,
                     "receiver": receiver, "scopes": body["scopes"], "user": user and user["uuid"],
                     "until": time.time() + seconds}
    return {"proof_id": str(uuid.uuid4()), "kind": PROOFS[token]["kind"], "proof_token": token,
            "expires_at": stamp(datetime.now(timezone.utc) + timedelta(seconds=seconds)), "issuing_app": issuer,
            "receiving_app": receiver, "user": user and {"uuid": user["uuid"], "id": user["id"], "kind": user["kind"]},
            "scopes": body["scopes"]}


def check_proof(token, kind, receiver, scope):
    proof = PROOFS.get(token)
    if not proof or proof["until"] <= time.time():
        raise Refused(401, "invalid_proof", "This proof is unknown or has expired.")
    if proof["kind"] != kind or proof["receiver"] != receiver or scope not in proof["scopes"]:
        raise Refused(403, "insufficient_scope", f"A valid proof with {scope} is required.")
    if proof["user"] and ACCOUNTS[proof["user"]]["status"] != "active":
        raise Refused(401, "invalid_proof", "The account behind this proof is closed.")
    return proof


def once(call, scope, key, asked, run):
    """The same key and input give the first answer again. The same key with other input is refused."""
    if not key:
        return run()
    saved = RECEIPTS.get((scope, key))
    if saved:
        if saved["asked"] != digest(asked):
            raise Refused(409, "idempotency_key_reused", "This operation key belongs to a different request.")
        call["replayed"] = True
        return saved["answer"]
    answer = run()
    RECEIPTS[(scope, key)] = {"asked": digest(asked), "answer": answer}
    return answer


def accounts(call):
    method, path, body, key = call["method"], call["path"], call["body"], call["key"]
    if (method, path) == ("GET", "/v1/userinfo"):
        account, family = verify_access(bearer(call))
        member = f"{family['app']}:{account['uuid']}"
        return 200, {**summary(account), "sub": account["uuid"], "membership_id": member, "name": account["display_name"],
                     "picture": account["pfp_url"], "version": 1}
    app = app_of(call)
    if path.startswith("/v1/oauth/"):
        return oauth(call, app)
    if (method, path) == ("POST", "/v1/events/ack"):
        if (app, body.get("feed"), body.get("receiver")) != (ORGANIZATIONS, "work_events", "organizations"):
            raise Refused(404, "receiver_not_found")
        if body["id"] > len(EVENTS):
            raise Refused(422, "unknown_event_id")
        FEED["acked"] = max(FEED["acked"] or 0, body["id"])
        return 204, b""
    if path == "/v1/proofs/user-verification":
        account, family = verify_access(text(body, "subject_token"))
        if family["app"] != app:
            raise Refused(403, "subject_token_wrong_app")
        return 201, once(call, f"{app}:user-proof", key, body, lambda: issue_proof(app, body, account))
    if path == "/v1/proofs/app-verification":
        return 201, once(call, f"{app}:app-proof", key, body, lambda: issue_proof(app, body))
    found = re.fullmatch(r"/v1/accounts/(by-id/)?([^/]+)", path)
    if found:
        account = find(found[2]) if found[1] else ACCOUNTS.get(found[2])
        if not account:
            raise Refused(404, "account_not_found", "No account has this id.")
        shown = summary(account)
        if account["status"] == "deleted":
            shown.update(id=None, display_name="", pfp_url="")
        return 200, shown
    found = re.fullmatch(r"/v1/apps/([^/]+)(/users/([^/]+))?", path)
    if found:
        if found[1] != app:
            raise Refused(403, "app_forbidden")
        if not found[2]:
            return 200, {"app_id": app, "name": app, "status": "active"}
        raise Refused(404, "user_not_found")
    if not path.startswith("/v1/internal/organizations/"):
        raise Refused(404, "not_found")
    if app != ORGANIZATIONS:
        raise Refused(403, "organizations_service_required", "Only Silicon Organizations may use this bridge.")
    return bridge(call, path.removeprefix("/v1/internal/organizations/").split("/"))


def oauth(call, app):
    form = call["body"]
    path, token = call["path"], form.get("token", "")
    if path == "/v1/oauth/introspect":
        try:
            account, family = verify_access(token, app)
        except Refused:
            return 200, {"active": False}
        if not allowed(account, app):
            return 200, {"active": False}
        return 200, {"active": True, "token_type": "access_token", "sub": account["uuid"], "aud": app, "client_id": app,
                     "exp": int(ACCESS[token]["until"]), "kind": account["kind"], "id": account["id"],
                     "membership_id": f"{app}:{account['uuid']}", "scope": "profile email"}
    if path == "/v1/oauth/revoke":
        known = ACCESS.get(token) or REFRESH.get(token)
        if known and known["family"]["app"] == app:
            known["family"]["ended"] = "signed_out"
        return 200, {}
    if path != "/v1/oauth/token":
        raise Refused(404, "not_found")

    def grant():
        kind = form.get("grant_type", "")
        if kind == "refresh_token":
            known = REFRESH.get(form.get("refresh_token", ""))
            if not known or known["family"]["app"] != app or known["family"]["ended"]:
                raise OAuthRefused(400, "invalid_grant", "This refresh token is not valid.")
            if known["used"]:
                known["family"]["ended"] = "refresh_token_reused"
                raise OAuthRefused(400, "invalid_grant", "This refresh token was already used.")
            known["used"] = True
            return tokens(known["family"])
        if kind == "authorization_code":
            known = CODES.get(form.get("code", ""))
            challenge = hashlib.sha256(form.get("code_verifier", "").encode()).digest()
            if (not known or known["used"] or known["app"] != app or known["redirect_uri"] != form.get("redirect_uri")
                    or known["challenge"] != base64.urlsafe_b64encode(challenge).rstrip(b"=").decode()):
                raise OAuthRefused(400, "invalid_grant", "This authorization code is not valid.")
        elif kind.endswith(":slt") or "slt" in form:
            known = SLTS.get(form.get("slt", ""))
            if not known or known["used"] or known["app"] != app or known["until"] <= time.time():
                raise OAuthRefused(400, "invalid_grant", "This short-lived token is not valid.")
        else:
            raise OAuthRefused(400, "unsupported_grant_type")
        known["used"] = True
        return session(ACCOUNTS[known["uuid"]], app)
    return 200, once(call, f"{app}:token", call["key"], form, grant)


def bridge(call, path):
    method, body, key = call["method"], call["body"], call["key"]
    if (method, path) == ("GET", ["events"]):
        after = int(call["query"].get("after", 0))
        items = [e for e in EVENTS if e["cursor"] > after][:200]
        return 200, {"items": items, "next_cursor": items[-1]["cursor"] if items else after}
    if (method, path) == ("POST", ["actor"]):
        return 200, account_value(verify_access(text(body, "access_token"), ORGANIZATIONS)[0])
    if (method, path) == ("POST", ["linked-accounts"]):
        account, _ = verify_access(text(body, "access_token"), ORGANIZATIONS)
        group = group_of(account["uuid"])
        emails = {e for a in group for e in a["emails"]}
        waiting = [i["id"] for i in INVITATIONS.values() if open_invitation(i)
                   and (i["account_uuid"] in [a["uuid"] for a in group] or i["email"] in emails)]
        return 200, {"main_uuid": main_of(account["uuid"]), "invitation_ids": waiting, "accounts": [
            {**summary(a), "org": organization_of(a), "is_main": a["uuid"] == main_of(a["uuid"]), "allowed": True,
             "reason": None} for a in group]}
    org = path[0]
    if not re.fullmatch(r"[a-z0-9_-]{3,30}", org):
        raise Refused(422, "invalid_org_id")
    if method == "PUT" and len(path) == 1:
        return 200, once(call, f"org:{org}:projection", key, body, lambda: project(org, body))
    if method == "POST" and path[1:] == ["accounts"]:
        actor = verify_access(body["actor_token"], ORGANIZATIONS)[0] if body.get("actor_token") else None
        asked = {**{k: v for k, v in body.items() if k != "actor_token"}, "actor_uuid": actor and actor["uuid"]}
        return 201, once(call, f"org:{org}:create", key, asked, lambda: create_work_account(org, body, actor))
    if method == "POST" and path[1:] == ["invitations"]:
        return 201, once(call, f"org:{org}:invitation", key, body, lambda: invite(org, body))
    if method == "POST" and path[1:] == ["mail"]:
        return 202, once(call, f"org:{org}:mail", key, body, lambda: mail(org, body, key))
    if method == "POST" and len(path) == 4 and path[1] == "invitations":
        return 200, invitation_action(call, org, path[2], path[3])
    if len(path) in (3, 4) and path[1] == "accounts":
        account = ACCOUNTS.get(path[2])
        if not account or account["org_id"] != org:
            raise Refused(404, "work_account_not_found", "This work account does not belong to this organization.")
        if method == "GET" and len(path) == 3:
            return 200, account_value(account)
        if method == "PUT" and path[3:] == ["policy"]:
            return 200, once(call, f"org:{org}:{path[2]}:policy", key, body, lambda: set_policy(account, body))
        if method == "POST" and len(path) == 4:
            asked = {k: v for k, v in body.items() if k != "proof_token"}
            return 200, once(call, f"org:{org}:{path[2]}:{path[3]}", key, asked,
                             lambda: account_action(org, account, path[3], body))
    raise Refused(404, "not_found")


def project(org, body):
    name, version, logo = text(body, "name").strip(), body.get("version", 1), body.get("logo_url")
    if len(name) > 100:
        raise Refused(422, "invalid_display_name")
    if logo is not None and (not isinstance(logo, str) or urllib.parse.urlparse(logo).scheme != "https"):
        raise Refused(422, "invalid_logo_url")
    old = PROJECTIONS.get(org)
    if old and (old["version"] > version or (old["version"] == version and (old["name"], old["logo_url"]) != (name, logo))):
        raise Refused(409, "stale_organization_projection", "The organization projection version is stale or already used.")
    PROJECTIONS[org] = {"org_id": org, "name": name, "logo_url": logo, "version": version}
    return PROJECTIONS[org]


def set_policy(account, policy):
    if policy.get("version", 0) < 1 or policy.get("mode") not in ("everywhere", "only", "except"):
        raise Refused(422, "invalid_org_policy")
    old = POLICIES.get(account["uuid"])
    if old and (old["version"] > policy["version"] or (old["version"] == policy["version"] and old != policy)):
        raise Refused(409, "stale_org_policy", "The policy version is stale or was already used for different settings.")
    POLICIES[account["uuid"]] = policy
    removed = sorted({f["app"] for f in FAMILIES.values()
                      if f["uuid"] == account["uuid"] and not f["ended"] and not allowed(account, f["app"])})
    for app in removed:
        end_sessions(account["uuid"], "organization_access_removed", app)
        record(account, "account.access_removed", app=app, details={"reason": "organization_policy"})
    return {"version": policy["version"], "removed_apps": removed}


def create_work_account(org, body, actor):
    kind, handle = text(body, "kind"), text(body, "handle")
    if org not in PROJECTIONS:
        raise Refused(404, "organization_not_found", "Register the organization projection before creating its accounts.")
    main, email, name = None, None, body.get("display_name") or handle
    invitation = None
    if body.get("invitation_id"):
        invitation = open_invitation(INVITATIONS.get(body["invitation_id"]), org)
        if invitation["handle"] != handle:
            raise Refused(409, "invitation_handle_mismatch")
        if actor and actor["kind"] != "carbon":
            raise Refused(403, "carbon_required")
        if actor and addressed_to(invitation, actor):
            main, name = actor["uuid"], actor["display_name"]
        else:
            proof = body.get("invitation_proof")
            if not proof:
                raise Refused(401, "invitation_proof_required", "Sign in to the invited account, or verify the invited email.")
            if proof != invitation["proof"]:
                raise Refused(401, "invalid_invitation_proof", "This invitation proof is invalid or expired.")
            if invitation["account_uuid"] or owner_of_email(invitation["email"]):
                raise Refused(409, "sign_in_required", "The invited email belongs to an account.")
            email, main, name = invitation["email"], actor and actor["uuid"], invitation["name"]
    elif actor and body.get("link_to_actor", True):
        if actor["org_id"]:
            raise Refused(403, "personal_account_required")
        if actor["kind"] != kind:
            raise Refused(422, "account_kind_mismatch")
        main = actor["uuid"]
    elif not actor and kind == "carbon":
        raise Refused(403, "invitation_required")
    account = new_account(kind, handle, name, org, [email] if email else [])
    set_policy(account, body.get("initial_policy") or {"version": 1, "mode": "everywhere"})
    if main:
        link(main, account["uuid"])
    if invitation:
        invitation.update(status="accepted", proof=None)
    record(account, "account.work_created", actor=actor and actor["uuid"], details={"id": account["id"], "kind": kind})
    slt = new_slt(account["uuid"], ORGANIZATIONS) if body.get("invitation_proof") else None
    return {"account": account_value(account), "stk": "stk_" + secrets.token_urlsafe(24) if kind == "silicon" else None,
            "slt": slt}


def account_action(org, account, action, body):
    result = {"ok": True}
    if action == "rename":
        identity = f"{account['id'].split(':')[0]}:{text(body, 'handle')}.{org}"
        if any(a["id"] == identity and a is not account for a in ACCOUNTS.values()):
            raise Refused(409, "work_handle_taken")
        account["id"] = identity
        result = account_value(account)
    elif action == "profile":
        if "pfp_url" in body and body["pfp_url"] is not None and not str(body["pfp_url"]).startswith("https://"):
            raise Refused(422, "invalid_pfp_url")
        account.update({k: body[k] for k in ("display_name", "timezone", "pfp_url") if body.get(k)})
        result = account_value(account)
    elif action == "stk":
        if account["kind"] != "silicon":
            raise Refused(422, "silicon_required")
        end_sessions(account["uuid"], "stk_rotated")
        result = {"stk": "stk_" + secrets.token_urlsafe(24)}
    elif action == "close":
        CLOSED_GROUPS[account["uuid"]] = [a["uuid"] for a in group_of(account["uuid"]) if a is not account]
        record(account, "account.close")
        close_account(account)
        return result
    elif action == "link-request":
        target = find(text(body, "target_id"))
        if not target:
            raise Refused(404, "account_not_found")
        if target["kind"] != "silicon" or target["org_id"] or target["status"] != "active":
            raise Refused(422, "personal_silicon_required", "Select an active personal Silicon.")
        result = {"request_id": str(uuid.uuid4()), "expires_at": stamp(datetime.now(timezone.utc) + timedelta(days=14))}
    elif action == "notify-linked":
        ting = body.get("notification") or {}
        recipients = [u for u in CLOSED_GROUPS.get(account["uuid"], []) if ACCOUNTS[u]["status"] == "active"]
        for recipient in recipients:
            relay(text(body, "proof_token"), {**ting, "for": recipient, "key": f"{ting['key']}:linked:{recipient}"})
        result = {"delivered": len(recipients)}
    else:
        raise Refused(404, "unknown_account_action")
    record(account, f"account.{action}")
    return result


CLOSED_GROUPS = {}


def relay(proof, ting):
    try:
        send_ting(check_proof(proof, "app_verification", "ting", "tings.send"), ting)
    except Refused as refused:
        raise Refused(503, "ting_delivery_failed", f"Ting refused a notification ({refused.code}).") from refused


def open_invitation(invitation, org=None):
    good = invitation and invitation["status"] == "pending" and invitation["until"] > time.time()
    if org is None:
        return good
    if not good or invitation["org_id"] != org:
        raise Refused(410, "invitation_unavailable", "This invitation is no longer pending.")
    return invitation


def addressed_to(invitation, actor):
    return invitation["account_uuid"] == actor["uuid"] or (invitation["email"] and invitation["email"] in actor["emails"])


def invite(org, body):
    identity, handle, back = text(body, "invite_id"), text(body, "handle"), text(body, "return_to")
    if not back.startswith(PAGES + "/"):
        raise Refused(422, "invalid_return_to", "return_to must be on the configured Silicon Organizations site.")
    target = body.get("account_uuid")
    if target:
        account = find(target)
        if not account:
            raise Refused(404, "account_not_found", "The invited Carbon was not found.")
        if account["kind"] != "carbon" or account["status"] != "active":
            raise Refused(422, "carbon_required", "Invite an active Carbon.")
    elif not body.get("email"):
        raise Refused(422, "invite_target_required")
    ticket = "sawi_" + secrets.token_urlsafe(24)
    INVITATIONS[identity] = {"id": identity, "org_id": org, "account_uuid": target, "handle": handle, "status": "pending",
                             "email": (body.get("email") or "").lower() or None, "proof": None, "name": None,
                             "until": time.time() + 14 * 86400}
    return {"invitation_id": identity, "ticket": ticket, "acceptance_url": f"{ACCOUNTS_PAGES}/work-invitations/{ticket}"}


def invitation_action(call, org, identity, action):
    body = call["body"]
    actor = verify_access(body["actor_token"], ORGANIZATIONS)[0] if body.get("actor_token") else None
    invitation = INVITATIONS.get(identity)
    if action == "check":
        open_invitation(invitation, org)
        owner = invitation["email"] and owner_of_email(invitation["email"])
        return {"can_accept": bool(actor and actor["kind"] == "carbon" and addressed_to(invitation, actor)),
                "linking_required": bool(invitation["account_uuid"] or owner)}
    asked = {**{k: v for k, v in body.items() if not k.endswith("_token")}, "actor_uuid": actor and actor["uuid"]}

    def run():
        if action == "notify":
            open_invitation(invitation, org)
            owner = invitation["account_uuid"] or (owner_of_email(invitation["email"]) or {}).get("uuid")
            if owner:
                ting = body["notification"]
                relay(text(body, "proof_token"), {**ting, "for": owner, "key": f"{ting['key']}:invite:{identity}"})
            return {"delivered": int(bool(owner))}
        if action == "decline":
            open_invitation(invitation, org)
            proof = body.get("invitation_proof")
            if not (proof and proof == invitation["proof"]) and not (actor and addressed_to(invitation, actor)):
                raise Refused(403, "invitation_recipient_required", "Declining requires proof of the invited account.")
            invitation["status"] = "declined"
            return {"updated": True}
        if action not in ("cancel", "resend"):
            raise Refused(422, "invalid_invitation_action")
        changed = bool(invitation and invitation["org_id"] == org and invitation["status"] == "pending")
        if changed and action == "cancel":
            invitation["status"] = "cancelled"
        elif changed:
            invitation["until"] = time.time() + 14 * 86400
        return {"updated": changed}
    return once(call, f"org:{org}:invite:{identity}:{action}", call["key"], asked, run)


def mail(org, body, key):
    subject, words = text(body, "subject"), text(body, "text_body")
    if org == "system" and (body.get("kind") != "bug_report" or body.get("to_uuid")):
        raise Refused(403, "report_recipient_forbidden")
    to = [body["to_email"].lower()] if body.get("to_email") else []
    if body.get("to_uuid"):
        account = ACCOUNTS.get(body["to_uuid"])
        invited = any(i["org_id"] == org and i["account_uuid"] == body["to_uuid"] for i in INVITATIONS.values())
        if not account or (account["org_id"] != org and not invited):
            raise Refused(403, "notification_recipient_forbidden", "Notify only this organization's work accounts.")
        group = [ACCOUNTS[u] for u in CLOSED_GROUPS.get(account["uuid"], [])] or group_of(account["uuid"])
        to += sorted({e for a in [account, *group] for e in a["emails"]})
    DELIVERED.append({"by": "mail", "org": org, "key": key, "to": to, "to_uuid": body.get("to_uuid"), "kind": body.get("kind"),
                      "subject": subject, "text": words, "at": time.time()})
    return {"queued": len(to), "message_ids": [str(uuid.uuid4()) for _ in to]}


def new_slt(account_uuid, app):
    slt = "slt_" + secrets.token_urlsafe(24)
    SLTS[slt] = {"uuid": account_uuid, "app": app, "used": False, "until": time.time() + 120}
    return slt


# ---- Ting -------------------------------------------------------------------------------------

def fits(schema, data):
    if schema.get("type") == "object" and not isinstance(data, dict):
        return False
    known = schema.get("properties", {})
    kinds = {"string": str, "object": dict}
    return (all(name in data for name in schema.get("required", []))
            and (schema.get("additionalProperties", True) or not set(data) - set(known))
            and all(isinstance(data[n], kinds.get(p.get("type"), object)) for n, p in known.items() if n in data))


def send_ting(proof, body):
    known = {"type", "data", "metadata", "for", "from", "session_id", "key", "delivery"}
    if set(body) - known or not isinstance(body.get("data"), dict):
        raise Refused(400, "invalid_request")
    kind, key, target, recipient = text(body, "type"), text(body, "key"), body.get("session_id"), body.get("for")
    if not kind.startswith(proof["issuer"] + "."):
        raise Refused(403, "permission_denied", "The type does not belong to the verified app.")
    saved = TING_KEYS.get((proof["issuer"], key))
    if saved:
        if saved["asked"] != digest(body):
            raise Refused(409, "idempotency_conflict", "This key was accepted with different content.")
        return 200, saved["answer"], True
    if kind not in TYPES:
        raise Refused(404, "not_found")
    if not fits(TYPES[kind]["schema"], body["data"]):
        raise Refused(400, "invalid_request", "data does not match this notification type's schema.")
    if target and target not in RECEIVERS:
        raise Refused(409, "session_gone", "The target session is inactive.")
    recipient = recipient or f"session:{target}"
    if (proof["issuer"], recipient) not in GRANTS:
        raise Refused(403, "recipient_not_registered", "The app does not have permission to notify this recipient.")
    ting = {"id": "msg_" + secrets.token_hex(8), "created_at": stamp(), "type": kind, "data": body["data"],
            "metadata": body.get("metadata", {}), "for": body.get("for"), "from": None, "session_id": target, "key": key,
            "silent": False, "read": False}
    answer = {"id": ting["id"], "created_at": ting["created_at"], "status": "accepted", "key": key, "mode": "normal",
              "silent": False, "for": ting["for"], "session_id": target}
    TING_KEYS[(proof["issuer"], key)] = {"asked": digest(body), "answer": answer}
    DELIVERED.append({"by": "ting", "key": key, "to_uuid": body.get("for"), "session": target, "kind": kind,
                      "data": body["data"], "at": time.time()})
    if target:
        receiver = RECEIVERS[target]
        # After the answer to the sender, as Ting offers its messages in a second step.
        threading.Timer(0.02, receiver.send_json, [{"op": "tings", "session_id": target, "tings": [ting]}]).start()
    return 202, answer, False


def ting(call):
    method, path, body = call["method"], call["path"], call["body"]
    if method != "POST":
        raise Refused(404, "not_found")
    if path == "/v1/subscriptions":
        proof = check_proof(bearer(call), "user_verification", "ting", "subscriptions.register")
        if body.get("app_id") != proof["issuer"] or body.get("for") != proof["user"]:
            raise Refused(403, "permission_denied", "The proof is for another app or account.")
        GRANTS.add((proof["issuer"], proof["user"]))
        return 201, {"id": "sub_" + secrets.token_hex(6), "app_id": body["app_id"], "for": body["for"], "active": True}
    if path == "/v1/tings":
        status, answer, call["replayed"] = send_ting(check_proof(bearer(call), "app_verification", "ting", "tings.send"), body)
        return status, answer
    found = re.fullmatch(r"/v1/apps/([^/]+)/types", path)
    if found:
        proof = check_proof(bearer(call), "app_verification", "ting", "types.manage")
        if set(body) != {"type", "description", "schema"} or not isinstance(body["schema"], dict):
            raise Refused(400, "invalid_request")
        if proof["issuer"] != found[1] or not body["type"].startswith(found[1] + "."):
            raise Refused(403, "permission_denied", "The type must belong to the app in the URL.")
        old = TYPES.get(body["type"])
        if old and old != body:
            raise Refused(409, "type_exists", "This type already has a different definition.")
        TYPES[body["type"]] = body
        return (200 if old else 201), body
    raise Refused(404, "not_found")


class Receiver:
    """One anonymous WebSocket receiver, as Ting 0.4 offers it to a live view."""

    def __init__(self, connection, source):
        self.connection, self.source, self.sending = connection, source, threading.Lock()
        self.id = "recv_" + secrets.token_hex(12)
        self.opened = time.time()

    def frame(self, kind, payload):
        size = len(payload)
        head = bytes([0x80 | kind]) + (bytes([size]) if size < 126 else b"\x7e" + struct.pack(">H", size) if size < 65536
                                       else b"\x7f" + struct.pack(">Q", size))
        with self.sending:
            self.connection.sendall(head + payload)

    def send_json(self, value):
        try:
            self.frame(1, json.dumps(value).encode())
        except OSError:
            pass

    def exactly(self, count):
        data = b""
        while len(data) < count:
            part = self.connection.recv(count - len(data))
            if not part:
                raise ConnectionError
            data += part
        return data

    def receive(self):
        first, second = self.exactly(2)
        size = second & 0x7F
        if size == 126:
            size = struct.unpack(">H", self.exactly(2))[0]
        elif size == 127:
            size = struct.unpack(">Q", self.exactly(8))[0]
        if not second & 0x80 or size > 1024 * 1024:
            raise ConnectionError
        mask, data = self.exactly(4), self.exactly(size)
        return first & 0x0F, bytes(b ^ mask[i % 4] for i, b in enumerate(data))

    def answer(self, body):
        request = body.get("request_id")
        try:
            with LOCK:
                if body.get("op") == "register":
                    if set(body) - {"op", "request_id", "app_ids", "timezone"}:
                        raise Refused(400, "invalid_request", "This stand-in only knows anonymous receivers.")
                    for app in body.get("app_ids", []):
                        if app not in APPS:
                            raise Refused(400, "invalid_request")
                        GRANTS.add((app, f"session:{self.id}"))
                    result = {"op": "registered", "session_id": self.id, "for": None, "app_ids": body.get("app_ids", [])}
                elif body.get("op") == "send":
                    proof = check_proof(body.get("proof_token"), "app_verification", "ting", "tings.send")
                    result = {**send_ting(proof, json.loads(body["body"]))[1], "op": "accepted"}
                else:
                    raise Refused(400, "invalid_request")
            return {**result, "request_id": request}
        except Refused as refused:
            return {"op": "error", "request_id": request, "error": {
                "code": refused.code, "message": refused.message, "hint": "", "retryable": False}}

    def run(self):
        with LOCK:
            RECEIVERS[self.id] = self
        try:
            self.send_json({"op": "ready", "session_id": self.id, "receiver_id": self.id, "protocol": "v1"})
            waiting = False
            while True:
                if not select.select([self.connection], [], [], 5)[0]:
                    if waiting:
                        return
                    self.frame(9, b"ping")
                    waiting = True
                    continue
                kind, data = self.receive()
                waiting = False
                if kind == 1:
                    self.send_json(self.answer(json.loads(data)))
                elif kind == 9:
                    self.frame(10, data)
                elif kind == 8:
                    return
        except (OSError, ValueError):
            return
        finally:
            with LOCK:
                RECEIVERS.pop(self.id, None)
                GRANTS.discard((ORGANIZATIONS, f"session:{self.id}"))


# ---- Contacts and Apps ----------------------------------------------------------------------------

def contacts(call):
    method, path, body, query = call["method"], call["path"], call["body"], call["query"]
    scheme, _, token = call["authorization"].partition(" ")
    if scheme != "Proof":
        raise Refused(401, "sign_in_required", "Sign in to Silicon Contacts.")
    scope = "contacts.write" if method == "POST" else "contacts.read"
    owner = check_proof(token, "user_verification", "silicon-contacts", scope)["user"]
    book = BOOKS.setdefault(owner, {})
    if (method, path) == ("GET", "/v1/me"):
        return 200, {"account": summary(ACCOUNTS[owner])}
    if (method, path) == ("GET", "/v1/lookup"):
        return 200, summary(person(query.get("q", "")))
    if (method, path) == ("GET", "/v1/contacts"):
        limit, offset = int(query.get("limit", 50)), int(query.get("offset", 0))
        if not 1 <= limit <= 200:
            raise Refused(422, "invalid_limit")
        rows = sorted(book.values(), key=lambda c: (c["name"].lower(), c["uuid"]))
        return 200, {"items": rows[offset:offset + limit], "total": len(rows), "offset": offset, "limit": limit}
    if (method, path) == ("POST", "/v1/contacts"):
        fields = {"id", "name", "note", "photo_id", "phone", "email", "birthday_month", "birthday_day", "birthday_year", "trust"}
        if set(body) - fields:
            raise Refused(422, "unknown_field")
        peer = person(text(body, "id"))
        if not text(body, "name").strip() or len(body["name"]) > 200 or not 1 <= (body.get("trust") or 1) <= 255:
            raise Refused(422, "invalid_contact")
        if peer["uuid"] == owner:
            raise Refused(422, "self_contact")
        if body.get("photo_id") and PHOTOS.get(body["photo_id"], {}).get("owner") != owner:
            raise Refused(422, "invalid_photo")
        return 200, save_contact(owner, peer, body)
    found = re.fullmatch(r"/v1/contacts/([^/]+)", path)
    if found and method == "GET":
        saved = book.get(person(found[1])["uuid"])
        if not saved:
            raise Refused(404, "contact_not_found", "This account is not in your contacts.")
        return 200, saved
    found = re.fullmatch(r"/v1/photos/([^/]+)", path)
    if found and method == "GET":
        photo = PHOTOS.get(found[1])
        if not photo or photo["owner"] != owner:
            raise Refused(404, "photo_not_found", "This photo was not found.")
        return 200, base64.b64decode(photo["png"])
    raise Refused(404, "not_found")


def person(identity):
    account = find(identity)
    if not account or account["status"] != "active":
        raise Refused(404, "account_not_found", "No account has this id.")
    return account


def save_contact(owner, peer, given):
    row = {"uuid": peer["uuid"], "account": summary(peer), "name": given["name"].strip(), "note": given.get("note") or "",
           "photo_id": given.get("photo_id"), "phone": given.get("phone") or "", "email": given.get("email") or "",
           **{k: given.get(k) for k in ("birthday_month", "birthday_day", "birthday_year")}, "trust": given.get("trust") or 1,
           "muted": False, "blocked": bool(given.get("blocked"))}
    BOOKS.setdefault(owner, {})[peer["uuid"]] = row
    return row


def catalog(call):
    if (call["method"], call["path"]) != ("GET", "/v1/apps"):
        raise Refused(404, "not_found")
    asked = call["query"].get("q", "").lower()
    listed = [{"app_id": a, "name": a.replace("-", " ").title()} for a in sorted(APPS)]
    return 200, {"items": [a for a in listed if asked in a["app_id"]]}


# ---- What the tests ask ---------------------------------------------------------------------------

def control(call):
    what, body = call["path"].strip("/"), call["body"] or {}
    if what == "account":
        account = new_account(body["kind"], body["name"], body.get("display_name", body["name"].title()),
                              emails=body.get("emails", []), pfp_url=body.get("pfp_url"))
        return 200, account
    if what == "slt":
        return 200, {"slt": new_slt(body["uuid"], body.get("app", ORGANIZATIONS))}
    if what == "code":
        code = "code_" + secrets.token_urlsafe(16)
        CODES[code] = {"uuid": body["uuid"], "app": body.get("app", ORGANIZATIONS), "redirect_uri": body["redirect_uri"],
                       "challenge": body["challenge"], "used": False}
        return 200, {"code": code}
    if what == "session":
        return 200, session(ACCOUNTS[body["uuid"]], body["app"])
    if what == "expire":
        ACCESS[body["access_token"]]["until"] = 0
        return 200, {}
    if what == "close":
        close_account(ACCOUNTS[body["uuid"]])
        return 200, {}
    if what == "change":
        ACCOUNTS[body["uuid"]].update(body["fields"])
        return 200, ACCOUNTS[body["uuid"]]
    if what == "event":
        record(ACCOUNTS[body["uuid"]], body["kind"], app=body.get("app"), details=body.get("details"))
        return 200, EVENTS[-1]
    if what == "prove":
        INVITATIONS[body["invite"]].update(proof="sawp_" + secrets.token_urlsafe(24), name=body["name"])
        return 200, {"invitation_proof": INVITATIONS[body["invite"]]["proof"]}
    if what == "contact":
        return 200, save_contact(body["owner"], ACCOUNTS[body["peer"]], body)
    if what == "photo":
        identity = str(uuid.uuid4())
        PHOTOS[identity] = {"owner": body["owner"], "png": body["png"]}
        return 200, {"id": identity}
    if what == "rule":  # status: refuse; delay: wait first; after: do it, then wait; lose: do it, but never answer
        RULES.append({"service": body["service"], "path": body["path"], "times": body.get("times", 1), "used": 0,
                      **{k: body[k] for k in ("status", "delay", "after", "lose", "method") if k in body}})
        return 200, {}
    if what == "rules":
        used, sources = [r["used"] for r in RULES], [r.get("source") for r in RULES]
        if body.get("clear"):
            RULES.clear()
        return 200, {"used": used, "sources": sources}
    if what == "received":
        return 200, {"calls": [c for c in RECEIVED if c["n"] > body.get("after", 0) and body.get("path", "") in c["path"]
                               and body.get("service", c["service"]) == c["service"]], "last": len(RECEIVED), "now": time.time()}
    if what == "delivered":
        return 200, {"items": DELIVERED[body.get("after", 0):], "last": len(DELIVERED)}
    if what == "state":
        return 200, {"accounts": ACCOUNTS, "projections": PROJECTIONS, "policies": POLICIES, "types": sorted(TYPES),
                     "subscriptions": sorted(r for a, r in GRANTS if a == ORGANIZATIONS), "app_secrets": APPS,
                     "receivers": [{"id": r.id, "source": r.source} for r in RECEIVERS.values()],
                     "events": len(EVENTS), "invitations": INVITATIONS}
    if what == "health":
        return 200, {"ok": True}
    raise Refused(404, "not_found")


# ---- HTTP -----------------------------------------------------------------------------------------

def bearer(call):
    scheme, _, token = call["authorization"].partition(" ")
    if scheme != "Bearer" or not token:
        raise Refused(401, "unauthenticated", "Send Authorization: Bearer.")
    return token


def app_of(call):
    wrong = OAuthRefused if call["path"].startswith("/v1/oauth/") else Refused
    scheme, _, given = call["authorization"].partition(" ")
    try:
        app, _, secret = base64.b64decode(given).decode().partition(":")
    except ValueError:
        app = secret = ""
    if scheme != "Basic" or app not in APPS or not hmac.compare_digest(APPS[app], secret):
        raise wrong(401, "invalid_client", "The app's credentials are wrong.")
    return app


SERVICES = {"accounts": (9000, accounts), "ting": (9001, ting), "contacts": (9002, contacts), "apps": (9003, catalog),
            "control": (9009, control)}


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    disable_nagle_algorithm = True

    def log_message(self, *_):
        pass

    def reply(self, status, value):
        raw = isinstance(value, bytes)
        data = value if raw else json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "image/png" if raw else "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def upgrade(self):
        key = self.headers["Sec-WebSocket-Key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", base64.b64encode(hashlib.sha1(key.encode()).digest()).decode())
        self.end_headers()
        self.wfile.flush()
        self.close_connection = True
        Receiver(self.connection, self.client_address[0]).run()

    def push(self, call):
        """The stream of Accounts' events. The newest one has the receiver, and starts after what was acknowledged."""
        app, query = app_of(call), call["query"]
        if (app, query.get("feed"), query.get("receiver")) != (ORGANIZATIONS, "work_events", "organizations"):
            raise Refused(403, "organizations_service_required")
        with LOCK:
            if FEED["acked"] is None:
                FEED["acked"] = int(query["after"])
            FEED["stream"] += 1
            mine, at, ready, spoke = FEED["stream"], FEED["acked"], False, time.time()
        self.close_connection = True
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(b": connected\nretry: 5000\n\n")
        while True:
            with LOCK:
                news, replaced = EVENTS[at:], FEED["stream"] != mine
            frames = "".join(f"event: {e['kind']}\ndata: {json.dumps(e)}\nid: {e['cursor']}\n\n" for e in news)
            at += len(news)
            if not ready:
                frames, ready = frames + "event: ready\ndata: {}\n\n", True
            if replaced:
                frames = 'event: stream.closed\ndata: {"message":"A newer stream has this name.","reason":"replaced"}\n\n'
            elif time.time() - spoke > 15:
                frames += ": heartbeat\n\n"
            if frames:
                self.wfile.write(frames.encode())
                spoke = time.time()
            if replaced:
                return
            time.sleep(0.05)

    def serve(self):
        service = self.server.service
        address = urllib.parse.urlsplit(self.path)
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        call = {"service": service, "method": self.command, "path": urllib.parse.unquote(address.path),
                "query": dict(urllib.parse.parse_qsl(address.query)), "key": self.headers.get("Idempotency-Key"),
                "authorization": self.headers.get("Authorization") or "", "body": {}, "replayed": False}
        if service == "ting" and call["path"] == "/v1/ws" and self.headers.get("Upgrade", "").lower() == "websocket":
            return self.upgrade()
        rule = None
        if service != "control":
            with LOCK:
                rule = next((r for r in RULES if r["service"] == service and r["used"] < r["times"]
                             and r.get("method", self.command) == self.command and re.search(r["path"], call["path"])), None)
                if rule:
                    rule["used"] += 1
                    rule["source"] = self.client_address[0]
        if rule and rule.get("delay"):
            time.sleep(rule["delay"])
        try:
            if raw:
                form = "form-urlencoded" in self.headers.get("Content-Type", "")
                call["body"] = dict(urllib.parse.parse_qsl(raw.decode())) if form else json.loads(raw)
            if rule and rule.get("status"):
                raise Refused(rule["status"], "test_outage", "A test makes this service fail.")
            if (service, call["path"]) == ("accounts", "/v1/events/stream"):
                return self.push(call)
            with LOCK:
                status, value = SERVICES[service][1](call)
        except OAuthRefused as refused:
            status, value = refused.status, {"error": refused.code, "error_description": refused.message}
        except Refused as refused:
            status, value = refused.status, {"error": {"code": refused.code, "message": refused.message, "hint": "A test."}}
        except (KeyError, TypeError, ValueError, AttributeError) as wrong:
            status, value = 422, {"error": {"code": "stand_in_input", "message": repr(wrong), "hint": "A test."}}
        if service != "control":
            with LOCK:
                RECEIVED.append({"n": len(RECEIVED) + 1, "service": service, "method": self.command, "path": call["path"],
                                 "query": call["query"], "key": call["key"], "status": status, "replayed": call["replayed"],
                                 "lost": bool(rule and rule.get("lose")), "source": self.client_address[0], "at": time.time()})
        if rule and rule.get("after"):
            time.sleep(rule["after"])
        if rule and rule.get("lose"):
            self.close_connection = True
            self.connection.shutdown(socket.SHUT_RDWR)
            return None
        return self.reply(status, value)

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = serve


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 256

    def handle_error(self, *_):
        pass  # A caller that went away.


def main():
    for name, (port, _) in SERVICES.items():
        server = Server(("0.0.0.0", port), Handler)
        server.service = name
        threading.Thread(target=server.serve_forever, daemon=True).start()
    print("The stand-ins answer.", flush=True)
    threading.Event().wait()


if __name__ == "__main__":
    main()
