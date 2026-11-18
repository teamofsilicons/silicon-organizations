"use client";
import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowRight, Plus } from "lucide-react";
import { Dialog, DialogContent } from "@/components/silicon-ui/dialog/dialog";
import { PeoplePicker, PersonLabel, MemberLabel } from "./people";
import { usePerson, useSavedPeople, type Person } from "@/lib/people";
import wizard from "./members-wizard.module.css";
import { WizardSteps } from "./wizard-steps";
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
  const [secureStep, setSecureStep] = useState(false);
  const [closeNotice, setCloseNotice] = useState(false);
  const [success, setSuccess] = useState("");
  useEffect(() => {
    if (!secureStep) return;
    const protect = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", protect);
    return () => window.removeEventListener("beforeunload", protect);
  }, [secureStep]);
  const editing =
    detail.members.find((member) => member.uuid === editingId) ?? null;
  const caps = detail.capabilities;
  const canInvite = caps.owner || caps.admin || caps.team_admins.length > 0;
  const saved = useSavedPeople();
  const members = detail.members.filter(
    (member) =>
      !member.removed_at &&
      `${member.id} ${member.display_name} ${saved.data?.[member.uuid]?.display_name ?? ""}`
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
            <Button
              variant="secondary"
              onClick={() => {
                setSuccess("");
                setAdding("silicon");
              }}
            >
              Create Silicon
            </Button>
            <Button
              onClick={() => {
                setSuccess("");
                setAdding("carbon");
              }}
            >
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
      {success ? (
        <Alert
          tone="success"
          title={success}
          onDismiss={() => setSuccess("")}
        />
      ) : null}
      <Card>
        <ul className="org-list">
          {members.map((member) => (
            <li key={member.uuid} className="org-row">
              <div className="org-row-text">
                <MemberLabel member={member} />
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
                  {invite.target_uuid && saved.data?.[invite.target_uuid] ? (
                    <PersonLabel person={saved.data[invite.target_uuid]!} />
                  ) : (
                    <strong>{invite.target}</strong>
                  )}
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
          if (!open && secureStep) setCloseNotice(true);
          else if (!open) setAdding(null);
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
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            document.getElementById("add-member-identity")?.focus();
          }}
        >
          {adding ? (
            <AddMember
              kind={adding}
              detail={detail}
              closeNotice={closeNotice}
              onCancel={() => setAdding(null)}
              onSecureChange={(secure) => {
                setSecureStep(secure);
                if (!secure) setCloseNotice(false);
              }}
              onDone={(message) => {
                setSuccess(message);
                setSecureStep(false);
                setCloseNotice(false);
                setAdding(null);
              }}
            />
          ) : null}
        </DialogContent>
      </Dialog>
      <Dialog
        open={!!editing}
        onOpenChange={(open) => {
          if (!open && secureStep) setCloseNotice(true);
          else if (!open) setEditingId(null);
        }}
      >
        <DialogContent
          className="org-member-dialog"
          title={`Manage ${(editing && saved.data?.[editing.uuid]?.display_name) || editing?.display_name || "member"}`}
          description={editing?.id ?? undefined}
        >
          {editing ? (
            <ManageMember
              member={editing}
              detail={detail}
              account={account}
              closeNotice={closeNotice}
              onSecureChange={(secure) => {
                setSecureStep(secure);
                if (!secure) setCloseNotice(false);
              }}
              onDone={() => setEditingId(null)}
            />
          ) : null}
        </DialogContent>
      </Dialog>
    </>
  );
}
async function copyStk(
  value: string,
  setStatus: (status: "copied" | "failed") => void,
) {
  try {
    await navigator.clipboard.writeText(value);
    setStatus("copied");
  } catch {
    setStatus("failed");
  }
}
function suggestHandle(value: string) {
  return value
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9_-]/g, "_")
    .slice(0, 30);
}
function AddMember({
  kind,
  detail,
  closeNotice,
  onCancel,
  onSecureChange,
  onDone,
}: {
  kind: "carbon" | "silicon";
  detail: OrgDetail;
  closeNotice: boolean;
  onCancel: () => void;
  onSecureChange: (secure: boolean) => void;
  onDone: (message: string) => void;
}) {
  const caps = detail.capabilities;
  const eligible = detail.teams.filter(
    (team) =>
      (caps.team_members || caps.team_admins.includes(team.id)) &&
      (!team.admin_team || caps.manage_admins),
  );
  const teamRequired = !caps.admin && !caps.owner;
  const [step, setStep] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const previousStep = useRef(step);
  useEffect(() => {
    if (previousStep.current !== step) {
      previousStep.current = step;
      heading.current?.focus({ preventScroll: true });
      content.current?.scrollTo({ top: 0 });
      heading.current?.closest('[role="dialog"]')?.scrollTo({ top: 0 });
    }
  }, [step]);
  const [target, setTarget] = useState("");
  const [picked, setPicked] = useState<Person | null>(null);
  const exact = usePerson(target, !picked);
  const recipient =
    picked ??
    (exact.person?.kind === "carbon" && !exact.person.id.includes(".")
      ? exact.person
      : undefined);
  const [handle, setHandle] = useState("");
  const [handleDirty, setHandleDirty] = useState(false);
  const [name, setName] = useState("");
  const [teams, setTeams] = useState<string[]>(() =>
    teamRequired && eligible.length === 1 ? [eligible[0]!.id] : [],
  );
  const [teamAdmins, setTeamAdmins] = useState<string[]>([]);
  const [admin, setAdmin] = useState(false);
  const [manageAdmins, setManageAdmins] = useState(false);
  const [settings, setSettings] = useState<Settings>({ ...emptySettings });
  const [secret, setSecret] = useState<string | null>(null);
  const secretArea = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (secret) secretArea.current?.focus();
  }, [secret]);
  const [copyStatus, setCopyStatus] = useState<"idle" | "copied" | "failed">(
    "idle",
  );
  const [advanced, setAdvanced] = useState(false);
  const action = useAction<{
    stk?: string;
    account?: { stk?: string };
    acceptance_url?: string;
  }>(`/orgs/${detail.org.org_id}/actions`);
  if (secret)
    return (
      <div className={`org-form ${wizard.form}`} ref={secretArea} tabIndex={-1}>
        <div className={wizard.content}>
          <Alert tone="warning" title="Save this STK now">
            Copy it and give it to the Silicon securely. It will not be shown
            again.
          </Alert>
          {closeNotice ? (
            <p role="status">
              Save the STK, then select “I saved the STK” to close this window.
            </p>
          ) : null}
          <code className="org-secret">{secret}</code>
          <Button
            type="button"
            onClick={() => void copyStk(secret, setCopyStatus)}
          >
            {copyStatus === "copied" ? "Copied" : "Copy STK"}
          </Button>
          {copyStatus === "copied" ? (
            <p role="status">Copied to clipboard.</p>
          ) : null}
          {copyStatus === "failed" ? (
            <p role="status">
              Clipboard access is unavailable. Select and copy the STK above.
            </p>
          ) : null}
        </div>
        <div className={`org-flow-footer ${wizard.footer}`}>
          <Button
            type="button"
            variant="secondary"
            onClick={() => {
              setSecret(null);
              onSecureChange(false);
              onDone("Silicon created");
            }}
          >
            I saved the STK
          </Button>
        </div>
      </div>
    );
  return (
    <form
      className={`org-form ${wizard.form}`}
      onSubmit={(event) => {
        event.preventDefault();
        if (step < 2) {
          if (step === 1 && teamRequired && !teams.length) return;
          setStep(step + 1);
          return;
        }
        onSecureChange(true);
        void action
          .mutateAsync({
            action: kind === "carbon" ? "invite" : "silicon_create",
            ...(kind === "carbon"
              ? {
                  target,
                  ...(recipient && !target.includes("@")
                    ? { target_uuid: recipient.uuid }
                    : {}),
                }
              : { display_name: name }),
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
            else {
              onSecureChange(false);
              onDone(
                kind === "carbon" ? "Invitation created" : "Silicon created",
              );
            }
          })
          .catch(() => onSecureChange(false));
      }}
    >
      <div className={wizard.content} ref={content}>
        <WizardSteps
          steps={["Details", "Teams & access", "Review"]}
          current={step}
        />
        <h3 ref={heading} tabIndex={-1} className={wizard.heading}>
          {step === 0
            ? "Start with the basics"
            : step === 1
              ? "Choose teams and access"
              : "Review before you finish"}
        </h3>
        {step === 0 ? (
          <>
            <p className="org-help">
              {kind === "carbon"
                ? "Who would you like to invite? They’ll use a separate work account in this organization."
                : "Give this Silicon a name and its own work identity."}
            </p>
            {kind === "carbon" ? (
              <PeoplePicker
                kind="carbon"
                personal
                allowEmail
                selected={picked}
                id="add-member-identity"
                label="Email or c:id"
                value={target}
                onChange={(next, person) => {
                  setPicked(person ?? null);
                  setTarget(next);
                  if (!handleDirty)
                    setHandle(
                      suggestHandle(next.replace(/^c:/i, "").split("@")[0]!),
                    );
                }}
                required
                placeholder="name@company.com or c:handle"
              />
            ) : (
              <Input
                id="add-member-identity"
                label="Display name"
                value={name}
                onChange={(event) => {
                  const next = event.target.value;
                  setName(next);
                  if (!handleDirty) setHandle(suggestHandle(next));
                }}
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
          </>
        ) : null}
        {step === 1 ? (
          <>
            <p className="org-help">
              {teamRequired
                ? "Choose at least one team you manage."
                : "These are optional and can be changed later."}
            </p>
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
                    (caps.team_admins_manage ||
                      caps.team_admins.includes(team.id)),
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
              <PolicyFields
                value={settings}
                onChange={setSettings}
                scope="member"
              />
            ) : null}
          </>
        ) : null}
        {step === 2 ? (
          <div className={wizard.review}>
            <div>
              <span>{kind === "carbon" ? "Invite" : "Name"}</span>
              {kind === "carbon" && recipient ? (
                <PersonLabel person={recipient} />
              ) : (
                <strong>{kind === "carbon" ? target : name}</strong>
              )}
              {kind === "carbon" && recipient && target.includes("@") && (
                <small>{target}</small>
              )}
            </div>
            <div>
              <span>Work account</span>
              <strong>
                {kind === "carbon" ? "c" : "si"}:{handle}.{detail.org.org_id}
              </strong>
            </div>
            <div>
              <span>Teams</span>
              <strong>
                {teams.length
                  ? eligible
                      .filter((team) => teams.includes(team.id))
                      .map((team) => team.name)
                      .join(", ")
                  : "None yet"}
              </strong>
            </div>
            <div>
              <span>Role</span>
              <strong>
                {admin
                  ? manageAdmins
                    ? "Org admin · Can manage admins"
                    : "Org admin"
                  : "Member"}
                {teamAdmins.length
                  ? ` · Team admin: ${eligible
                      .filter((team) => teamAdmins.includes(team.id))
                      .map((team) => team.name)
                      .join(", ")}`
                  : ""}
              </strong>
            </div>
            {settings.extra_apps.length || settings.excluded_apps.length ? (
              <div>
                <span>Member app access</span>
                <strong>
                  {[
                    settings.extra_apps.length
                      ? `Extra: ${settings.extra_apps.join(", ")}`
                      : "",
                    settings.excluded_apps.length
                      ? `Excluded: ${settings.excluded_apps.join(", ")}`
                      : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </strong>
              </div>
            ) : null}
            <p>
              {kind === "carbon"
                ? "The invitation will be emailed and stays open for two weeks."
                : "The organization will be its custodian. You’ll receive its STK once, after creation."}
            </p>
          </div>
        ) : null}
        <Problem error={action.error} />
        {closeNotice && action.isPending ? (
          <p role="status">
            Please wait for this action to finish before closing.
          </p>
        ) : null}
      </div>
      <div className={`org-flow-footer ${wizard.footer}`}>
        <Button
          type="button"
          variant="ghost"
          disabled={action.isPending}
          onClick={() => {
            if (step === 0) onCancel();
            else {
              action.reset();
              setStep(step - 1);
            }
          }}
        >
          {step ? (
            <>
              <ArrowLeft size={15} />
              Back
            </>
          ) : (
            "Cancel"
          )}
        </Button>
        <span className={wizard.stepCount}>{step + 1} of 3</span>
        <Button
          type="submit"
          loading={action.isPending}
          disabled={step === 1 && teamRequired && !teams.length}
        >
          {step < 2 ? (
            <>
              Continue
              <ArrowRight size={15} />
            </>
          ) : kind === "carbon" ? (
            "Send invitation"
          ) : (
            "Create Silicon"
          )}
        </Button>
      </div>
    </form>
  );
}
function ManageMember({
  member,
  detail,
  account,
  closeNotice,
  onSecureChange,
  onDone,
}: {
  member: Member;
  detail: OrgDetail;
  account: Account;
  closeNotice: boolean;
  onSecureChange: (secure: boolean) => void;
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
  const [linkPerson, setLinkPerson] = useState<Person | null>(null);
  const exactLink = usePerson(personalId, !linkPerson);
  const [requestedLink, setRequestedLink] = useState<string | null>(null);
  const [secret, setSecret] = useState<string | null>(null);
  const secretArea = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (secret) secretArea.current?.focus();
  }, [secret]);
  const [confirmRotate, setConfirmRotate] = useState(false);
  const [copyStatus, setCopyStatus] = useState<"idle" | "copied" | "failed">(
    "idle",
  );
  const [notice, setNotice] = useState("");
  const [confirmRemove, setConfirmRemove] = useState(false);
  const act = useAction<{
    stk?: string;
    request_id?: string;
    expires_at?: number;
  }>(`/orgs/${detail.org.org_id}/actions`);
  const run = (body: Record<string, unknown>, successMessage?: string) => {
    setNotice("");
    return act
      .mutateAsync(body)
      .then((result) => {
        if (successMessage) setNotice(successMessage);
        return result;
      })
      .catch(() => null);
  };
  const canAdmin =
    caps.owner ||
    (caps.manage_admins && !member.manage_admins && !member.owner);
  const adminTeams = detail.teams.filter(
    (team) => team.admin_team && team.members.includes(member.uuid),
  );
  // Mirrors the API: removing a member, or signing in as it, needs authority over its role.
  const canControl =
    member.uuid === account.uuid ||
    !memberIsAdmin(member, detail.teams) ||
    canAdmin;
  return (
    <div className="org-form">
      <Problem error={act.error} />
      {notice ? <Alert tone="success" title={notice} role="status" /> : null}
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
          void run(
            { action: "member_rename", member: member.uuid, handle },
            "Work handle saved",
          );
        }}
      >
        <Input
          label="Work handle"
          value={handle}
          onChange={(event) => {
            setHandle(event.target.value.toLowerCase());
            setNotice("");
          }}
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
              void run(
                {
                  action: "admin_set",
                  member: member.uuid,
                  admin: on === true,
                  manage_admins: on === true ? member.manage_admins : false,
                },
                "Admin role updated",
              )
            }
          />
          {caps.owner && member.admin ? (
            <Checkbox
              label="Manage admins"
              checked={member.manage_admins}
              disabled={act.isPending}
              onCheckedChange={(on) =>
                void run(
                  {
                    action: "admin_set",
                    member: member.uuid,
                    admin: true,
                    manage_admins: on === true,
                  },
                  "Admin permission updated",
                )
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
            void run(
              { action: "owner_offer", member: member.uuid },
              "Ownership offer sent",
            )
          }
        >
          Invite to become an owner
        </Button>
      ) : null}
      <fieldset>
        <legend>Member app access</legend>
        <PolicyFields
          value={settings}
          onChange={(value) => {
            setSettings(value);
            setNotice("");
          }}
          scope="member"
        />
        <Button
          variant="secondary"
          loading={act.isPending}
          onClick={() =>
            void run(
              {
                action: "policy_update",
                scope: "member",
                member: member.uuid,
                settings,
              },
              "App access saved",
            )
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
            void run(
              {
                action: "silicon_update",
                member: member.uuid,
                display_name: displayName,
                ...(timezone ? { timezone } : {}),
                ...(picture !== (member.pfp_url ?? "")
                  ? { pfp_url: picture || null }
                  : {}),
              },
              "Silicon profile saved",
            );
          }}
        >
          <Input
            label="Silicon display name"
            value={displayName}
            onChange={(event) => {
              setDisplayName(event.target.value);
              setNotice("");
            }}
            required
            maxLength={100}
          />
          <Input
            label="Timezone"
            value={timezone}
            onChange={(event) => {
              setTimezone(event.target.value);
              setNotice("");
            }}
            placeholder="Asia/Kolkata"
            description="Use an IANA timezone, such as Asia/Kolkata."
          />
          <Input
            label="Profile image URL"
            type="url"
            pattern="https://.*"
            value={picture}
            onChange={(event) => {
              setPicture(event.target.value);
              setNotice("");
            }}
            placeholder="https://…"
            description="Use an HTTPS image address, or leave empty to clear it."
          />
          <Button type="submit" variant="secondary" loading={act.isPending}>
            Save Silicon profile
          </Button>
        </form>
      ) : null}
      {member.kind === "silicon" && canControl ? (
        <form
          className="org-form"
          onSubmit={(event) => {
            event.preventDefault();
            void run({
              action: "silicon_link",
              member: member.uuid,
              target_id: personalId,
              target_uuid: (linkPerson ?? exactLink.person)?.uuid,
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
            <PeoplePicker
              kind="silicon"
              personal
              selected={linkPerson}
              label="Personal Silicon ID"
              value={personalId}
              onChange={(raw, person) => {
                setLinkPerson(person ?? null);
                setPersonalId(raw.toLowerCase());
                setRequestedLink(null);
                setNotice("");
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
      {member.kind === "silicon" && canControl ? (
        <div className="org-form">
          {!secret && !confirmRotate ? (
            <Button variant="secondary" onClick={() => setConfirmRotate(true)}>
              Rotate Silicon STK
            </Button>
          ) : null}
          {confirmRotate && !secret ? (
            <>
              <Alert tone="warning" title="Rotate this Silicon’s STK?">
                Its current STK will stop working immediately. Update any
                software that uses it. The replacement is shown only once.
              </Alert>
              {closeNotice && act.isPending ? (
                <p role="status">
                  Please wait for the rotation to finish before closing.
                </p>
              ) : null}
              <div className="org-actions">
                <Button
                  variant="secondary"
                  disabled={act.isPending}
                  onClick={() => setConfirmRotate(false)}
                >
                  Keep current STK
                </Button>
                <Button
                  variant="danger"
                  loading={act.isPending}
                  onClick={() => {
                    onSecureChange(true);
                    void run({
                      action: "silicon_rotate",
                      member: member.uuid,
                    }).then((result) => {
                      if (result?.stk) {
                        setSecret(result.stk);
                        setConfirmRotate(false);
                        act.reset();
                      } else onSecureChange(false);
                    });
                  }}
                >
                  Rotate and show new STK
                </Button>
              </div>
            </>
          ) : null}
          {secret ? (
            <div className="org-form" ref={secretArea} tabIndex={-1}>
              <Alert tone="warning" title="Save the new STK now">
                The old one no longer works. This replacement will not be shown
                again.
              </Alert>
              {closeNotice ? (
                <p role="status">
                  Save the STK, then select “I saved the STK” to close this
                  window.
                </p>
              ) : null}
              <code className="org-secret">{secret}</code>
              <Button
                variant="secondary"
                onClick={() => void copyStk(secret, setCopyStatus)}
              >
                {copyStatus === "copied" ? "Copied" : "Copy STK"}
              </Button>
              {copyStatus === "copied" ? (
                <p role="status">Copied to clipboard.</p>
              ) : null}
              {copyStatus === "failed" ? (
                <p role="status">
                  Clipboard access is unavailable. Select and copy the STK
                  above.
                </p>
              ) : null}
              <Button
                onClick={() => {
                  setSecret(null);
                  setCopyStatus("idle");
                  onSecureChange(false);
                }}
              >
                I saved the STK
              </Button>
            </div>
          ) : null}
        </div>
      ) : null}
      {!member.owner && member.uuid !== account.uuid && canControl ? (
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
