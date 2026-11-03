"use client";
import { useState } from "react";
import { Plus, Users } from "lucide-react";
import { Dialog, DialogContent } from "@/components/silicon-ui/dialog/dialog";
import { useAction } from "@/lib/api";
import {
  emptySettings,
  memberIsAdmin,
  type OrgDetail,
  type Account,
  type Member,
  type Settings,
} from "@/lib/types";
import {
  Button,
  Card,
  Heading,
  Input,
  Checkbox,
  Problem,
  Tag,
  TeamPicker,
  PolicyFields,
  Alert,
  date,
} from "./parts";
export function Members({
  detail,
  account,
}: {
  detail: OrgDetail;
  account: Account;
}) {
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState<"carbon" | "silicon" | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const editing =
    detail.members.find((member) => member.uuid === editingId) ?? null;
  const caps = detail.capabilities;
  const canInvite = caps.owner || caps.admin || caps.team_admins.length > 0;
  const members = detail.members.filter(
    (member) =>
      !member.removed_at &&
      `${member.id} ${member.display_name}`
        .toLowerCase()
        .includes(query.toLowerCase()),
  );
  const action = useAction(`/orgs/${detail.org.org_id}/actions`);
  return (
    <>
      <Heading
        title="Members"
        description="Every member has a separate work account owned by this organization."
      >
        {canInvite ? (
          <>
            <Button variant="secondary" onClick={() => setAdding("silicon")}>
              Create Silicon
            </Button>
            <Button onClick={() => setAdding("carbon")}>
              <Plus size={16} />
              Invite Carbon
            </Button>
          </>
        ) : null}
      </Heading>
      <Input
        label="Find a member"
        placeholder="Search name or work ID"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        aria-label="Search members"
      />
      <Problem error={action.error} />
      <Card>
        <ul className="org-list">
          {members.map((member) => (
            <li key={member.uuid} className="org-row">
              <Users size={20} />
              <div className="org-row-text">
                <strong>{member.display_name}</strong>
                <small>{member.id}</small>
                <div className="org-tags">
                  <Tag>{member.kind === "carbon" ? "Carbon" : "Silicon"}</Tag>
                  {member.owner ? (
                    <Tag>Owner</Tag>
                  ) : memberIsAdmin(member, detail.teams) ? (
                    <Tag>{member.admin ? "Admin" : "Admin via team"}</Tag>
                  ) : null}
                  {member.manage_admins ? <Tag>Manage admins</Tag> : null}
                  {member.uuid === account.uuid ? <Tag>You</Tag> : null}
                </div>
              </div>
              {caps.owner || caps.admin ? (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setEditingId(member.uuid)}
                >
                  Manage
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
        {!members.length ? <p>No members match your search.</p> : null}
      </Card>
      {canInvite && detail.invites.length ? (
        <Card title="Invitations">
          <div>
            {detail.invites.map((invite) => (
              <div key={invite.id} className="org-row">
                <div className="org-row-text">
                  <strong>{invite.target}</strong>
                  <small>
                    c:{invite.handle}.{detail.org.org_id} · {invite.status}
                  </small>
                  <small>Expires {date(invite.expires_at)}</small>
                </div>
                {invite.status === "pending" ? (
                  <div className="org-row-actions">
                    <Button
                      size="sm"
                      variant="secondary"
                      loading={action.isPending}
                      onClick={() =>
                        void action
                          .mutateAsync({
                            action: "invite_resend",
                            invite: invite.id,
                          })
                          .catch(() => {})
                      }
                    >
                      Resend
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      loading={action.isPending}
                      onClick={() =>
                        void action
                          .mutateAsync({
                            action: "invite_cancel",
                            invite: invite.id,
                          })
                          .catch(() => {})
                      }
                    >
                      Cancel invite
                    </Button>
                  </div>
                ) : null}
              </div>
            ))}
          </div>
        </Card>
      ) : null}
      <Dialog
        open={!!adding}
        onOpenChange={(open) => {
          if (!open) setAdding(null);
        }}
      >
        <DialogContent
          title={
            adding === "silicon" ? "Create an org Silicon" : "Invite a Carbon"
          }
          description={
            adding === "silicon"
              ? "The organization is this Silicon’s custodian. Its STK is shown once."
              : "Set up the work account now. The Carbon has two weeks to accept."
          }
        >
          {adding ? (
            <AddMember
              kind={adding}
              detail={detail}
              onDone={() => setAdding(null)}
            />
          ) : null}
        </DialogContent>
      </Dialog>
      <Dialog
        open={!!editing}
        onOpenChange={(open) => {
          if (!open) setEditingId(null);
        }}
      >
        <DialogContent
          className="org-member-dialog"
          title={`Manage ${editing?.display_name ?? "member"}`}
          description={editing?.id ?? undefined}
        >
          {editing ? (
            <ManageMember
              member={editing}
              detail={detail}
              account={account}
              onDone={() => setEditingId(null)}
            />
          ) : null}
        </DialogContent>
      </Dialog>
    </>
  );
}
function AddMember({
  kind,
  detail,
  onDone,
}: {
  kind: "carbon" | "silicon";
  detail: OrgDetail;
  onDone: () => void;
}) {
  const [target, setTarget] = useState("");
  const [handle, setHandle] = useState("");
  const [handleDirty, setHandleDirty] = useState(false);
  const [name, setName] = useState("");
  const [teams, setTeams] = useState<string[]>([]);
  const [teamAdmins, setTeamAdmins] = useState<string[]>([]);
  const [admin, setAdmin] = useState(false);
  const [manageAdmins, setManageAdmins] = useState(false);
  const [settings, setSettings] = useState<Settings>({ ...emptySettings });
  const [secret, setSecret] = useState<string | null>(null);
  const [advanced, setAdvanced] = useState(false);
  const caps = detail.capabilities;
  const action = useAction<{
    stk?: string;
    account?: { stk?: string };
    acceptance_url?: string;
  }>(`/orgs/${detail.org.org_id}/actions`);
  const eligible = detail.teams.filter(
    (team) =>
      (caps.team_members || caps.team_admins.includes(team.id)) &&
      (!team.admin_team || caps.manage_admins),
  );
  if (secret)
    return (
      <div className="org-form">
        <p>
          Copy this STK and give it to the Silicon securely. It will not be
          shown again.
        </p>
        <code className="org-secret">{secret}</code>
        <Button onClick={() => void navigator.clipboard.writeText(secret)}>
          Copy STK
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            setSecret(null);
            onDone();
          }}
        >
          I saved the STK
        </Button>
      </div>
    );
  return (
    <form
      className="org-form"
      onSubmit={(event) => {
        event.preventDefault();
        void action
          .mutateAsync({
            action: kind === "carbon" ? "invite" : "silicon_create",
            ...(kind === "carbon" ? { target } : { display_name: name }),
            handle,
            teams,
            team_admins: teamAdmins,
            admin,
            manage_admins: manageAdmins,
            settings,
          })
          .then((result) => {
            const stk = result.stk ?? result.account?.stk;
            action.reset();
            if (stk) setSecret(stk);
            else onDone();
          })
          .catch(() => {});
      }}
    >
      {kind === "carbon" ? (
        <Input
          label="Email or c:id"
          value={target}
          onChange={(event) => {
            const next = event.target.value;
            setTarget(next);
            if (!handleDirty)
              setHandle(
                next
                  .replace(/^c:/, "")
                  .split("@")[0]!
                  .toLowerCase()
                  .replace(/[^a-z0-9_-]/g, "_")
                  .slice(0, 30),
              );
          }}
          required
          placeholder="name@company.com or c:handle"
        />
      ) : (
        <Input
          label="Display name"
          value={name}
          onChange={(event) => setName(event.target.value)}
          required
          maxLength={100}
        />
      )}
      <Input
        label="Work handle"
        value={handle}
        onChange={(event) => {
          setHandleDirty(true);
          setHandle(event.target.value.toLowerCase());
        }}
        pattern="[a-z0-9_-]{3,30}"
        minLength={3}
        maxLength={30}
        required
        description={`${kind === "carbon" ? "c" : "si"}:${handle || "handle"}.${detail.org.org_id}`}
      />
      <TeamPicker
        teams={eligible}
        value={teams}
        onChange={(next) => {
          setTeams(next);
          setTeamAdmins(teamAdmins.filter((id) => next.includes(id)));
        }}
      />
      {teams.length ? (
        <TeamPicker
          label="Team admin in"
          teams={eligible.filter(
            (team) =>
              teams.includes(team.id) &&
              (caps.team_admins_manage || caps.team_admins.includes(team.id)),
          )}
          value={teamAdmins}
          onChange={setTeamAdmins}
        />
      ) : null}
      {caps.manage_admins || caps.owner ? (
        <Checkbox
          label="Org admin"
          checked={admin}
          onCheckedChange={(on) => {
            setAdmin(on === true);
            if (!on) setManageAdmins(false);
          }}
        />
      ) : null}
      {caps.owner && admin ? (
        <Checkbox
          label="Manage admins"
          description="Can appoint and remove other admins. Only owners can remove this permission."
          checked={manageAdmins}
          onCheckedChange={(on) => setManageAdmins(on === true)}
        />
      ) : null}
      {caps.admin || caps.owner ? (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => setAdvanced(!advanced)}
        >
          {advanced ? "Hide" : "Set"} member app access
        </Button>
      ) : null}
      {advanced ? (
        <PolicyFields value={settings} onChange={setSettings} scope="member" />
      ) : null}
      <Problem error={action.error} />
      <Button type="submit" loading={action.isPending}>
        {kind === "carbon" ? "Send invitation" : "Create Silicon"}
      </Button>
    </form>
  );
}
function ManageMember({
  member,
  detail,
  account,
  onDone,
}: {
  member: Member;
  detail: OrgDetail;
  account: Account;
  onDone: () => void;
}) {
  const caps = detail.capabilities;
  const [handle, setHandle] = useState(
    member.id?.split(":")[1]?.split(".")[0] ?? "",
  );
  const [settings, setSettings] = useState({ ...member.settings });
  const [displayName, setDisplayName] = useState(member.display_name);
  const [timezone, setTimezone] = useState(member.timezone ?? "");
  const [picture, setPicture] = useState(member.pfp_url ?? "");
  const [personalId, setPersonalId] = useState("");
  const [requestedLink, setRequestedLink] = useState<string | null>(null);
  const [secret, setSecret] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const act = useAction<{
    stk?: string;
    request_id?: string;
    expires_at?: number;
  }>(`/orgs/${detail.org.org_id}/actions`);
  const run = (body: Record<string, unknown>) =>
    act.mutateAsync(body).catch(() => null);
  const canAdmin =
    caps.owner ||
    (caps.manage_admins && !member.manage_admins && !member.owner);
  const adminTeams = detail.teams.filter(
    (team) => team.admin_team && team.members.includes(member.uuid),
  );
  return (
    <div className="org-form">
      <Problem error={act.error} />
      {adminTeams.length && !member.owner ? (
        <Alert title="Admin through team membership" tone="info">
          {adminTeams.map((team) => team.name).join(", ")} grants this member
          org admin access. Turning off the direct Org admin role below does not
          remove that access. Change the admin team’s membership to remove it.
        </Alert>
      ) : null}
      <form
        className="org-form"
        onSubmit={(event) => {
          event.preventDefault();
          void run({ action: "member_rename", member: member.uuid, handle });
        }}
      >
        <Input
          label="Work handle"
          value={handle}
          onChange={(event) => setHandle(event.target.value.toLowerCase())}
          pattern="[a-z0-9_-]{3,30}"
          minLength={3}
          maxLength={30}
          required
          description="The previous handle stays reserved for ten days."
        />
        <Button type="submit" variant="secondary" loading={act.isPending}>
          Save handle
        </Button>
      </form>
      {!member.owner && canAdmin ? (
        <div className="org-form">
          <Checkbox
            label="Org admin"
            checked={member.admin}
            disabled={act.isPending}
            onCheckedChange={(on) =>
              void run({
                action: "admin_set",
                member: member.uuid,
                admin: on === true,
                manage_admins: on === true ? member.manage_admins : false,
              })
            }
          />
          {caps.owner && member.admin ? (
            <Checkbox
              label="Manage admins"
              checked={member.manage_admins}
              disabled={act.isPending}
              onCheckedChange={(on) =>
                void run({
                  action: "admin_set",
                  member: member.uuid,
                  admin: true,
                  manage_admins: on === true,
                })
              }
            />
          ) : null}
        </div>
      ) : null}
      {caps.owner && !member.owner ? (
        <Button
          variant="secondary"
          loading={act.isPending}
          onClick={() =>
            void run({ action: "owner_offer", member: member.uuid })
          }
        >
          Invite to become an owner
        </Button>
      ) : null}
      <fieldset>
        <legend>Member app access</legend>
        <PolicyFields value={settings} onChange={setSettings} scope="member" />
        <Button
          variant="secondary"
          loading={act.isPending}
          onClick={() =>
            void run({
              action: "policy_update",
              scope: "member",
              member: member.uuid,
              settings,
            })
          }
        >
          Save app access
        </Button>
      </fieldset>
      {member.kind === "silicon" ? (
        <form
          className="org-form"
          onSubmit={(event) => {
            event.preventDefault();
            void run({
              action: "silicon_update",
              member: member.uuid,
              display_name: displayName,
              ...(timezone ? { timezone } : {}),
              ...(picture !== (member.pfp_url ?? "")
                ? { pfp_url: picture || null }
                : {}),
            });
          }}
        >
          <Input
            label="Silicon display name"
            value={displayName}
            onChange={(event) => setDisplayName(event.target.value)}
            required
            maxLength={100}
          />
          <Input
            label="Timezone"
            value={timezone}
            onChange={(event) => setTimezone(event.target.value)}
            placeholder="Asia/Kolkata"
            description="Use an IANA timezone, such as Asia/Kolkata."
          />
          <Input
            label="Profile image URL"
            type="url"
            pattern="https://.*"
            value={picture}
            onChange={(event) => setPicture(event.target.value)}
            placeholder="https://…"
            description="Use an HTTPS image address, or leave empty to clear it."
          />
          <Button type="submit" variant="secondary" loading={act.isPending}>
            Save Silicon profile
          </Button>
        </form>
      ) : null}
      {member.kind === "silicon" ? (
        <form
          className="org-form"
          onSubmit={(event) => {
            event.preventDefault();
            void run({
              action: "silicon_link",
              member: member.uuid,
              target_id: personalId,
            }).then((result) => {
              if (result?.request_id)
                setRequestedLink(
                  result.expires_at
                    ? date(result.expires_at)
                    : "the expiry shown in Accounts",
                );
            });
          }}
        >
          <fieldset>
            <legend>Link a personal Silicon</legend>
            <p className="org-help">
              Send a request to the personal Silicon or its Carbon custodian.
              They must approve in Accounts before either account is linked.
              Their apps and history stay separate.
            </p>
            <Input
              label="Personal Silicon ID"
              value={personalId}
              onChange={(event) => {
                setPersonalId(event.target.value.toLowerCase());
                setRequestedLink(null);
              }}
              pattern="si:[a-z0-9_-]{3,30}"
              required
              placeholder="si:handle"
            />
            {requestedLink ? (
              <Alert tone="success" title="Link request sent">
                The recipient can approve it in Accounts → Your accounts. It
                expires {requestedLink}.
              </Alert>
            ) : null}
            <Button type="submit" variant="secondary" loading={act.isPending}>
              Request account link
            </Button>
          </fieldset>
        </form>
      ) : null}
      {member.kind === "silicon" ? (
        <div className="org-form">
          <Button
            variant="secondary"
            loading={act.isPending}
            onClick={() =>
              void run({ action: "silicon_rotate", member: member.uuid }).then(
                (result) => {
                  if (result?.stk) {
                    setSecret(result.stk);
                    act.reset();
                  }
                },
              )
            }
          >
            Rotate Silicon STK
          </Button>
          {secret ? (
            <>
              <p className="org-help">
                Save this STK now. The old one no longer works.
              </p>
              <code className="org-secret">{secret}</code>
              <Button
                variant="secondary"
                onClick={() => void navigator.clipboard.writeText(secret)}
              >
                Copy STK
              </Button>
            </>
          ) : null}
        </div>
      ) : null}
      {!member.owner &&
      member.uuid !== account.uuid &&
      (!memberIsAdmin(member, detail.teams) || canAdmin) ? (
        <div className="org-form">
          {confirmRemove ? (
            <>
              <p>
                Close {member.id}, sign it out of every app, and remove this
                member? Their personal account will be kept.
              </p>
              <Button
                variant="danger"
                loading={act.isPending}
                onClick={() =>
                  void run({
                    action: "member_remove",
                    member: member.uuid,
                  }).then((result) => {
                    if (result) onDone();
                  })
                }
              >
                Remove member and close account
              </Button>
              <Button
                variant="secondary"
                onClick={() => setConfirmRemove(false)}
              >
                Cancel removal
              </Button>
            </>
          ) : (
            <Button variant="ghost" onClick={() => setConfirmRemove(true)}>
              Remove from organization
            </Button>
          )}
        </div>
      ) : null}
      {member.owner ? (
        <p className="org-help">
          Owners can only be removed through a vote in Owners & votes.
        </p>
      ) : null}
    </div>
  );
}
