"use client";
import { useState } from "react";
import { KeyRound, ShieldCheck, UserMinus } from "lucide-react";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { useToastStack } from "@teamofsilicons/silicon-ui/toast-stack";
import { useAction } from "@/lib/api";
import { go, orgHref } from "@/lib/navigation";
import { usePerson, type Person } from "@/lib/people";
import {
  memberIsAdmin,
  type Account,
  type Member,
  type OrgDetail,
} from "@/lib/types";
import { SavedOnce, useStayOnPage } from "./flow";
import { RoleBadges } from "./members";
import {
  AccountAvatar,
  Alert,
  Button,
  Checkbox,
  date,
  Input,
  Page,
  PolicyFields,
  Problem,
  Row,
  Section,
  styles,
  Tile,
  When,
} from "./parts";
import { PeoplePicker, useKnown } from "./people";

/** Everything an owner or admin can change about one member. */
export function MemberPage({
  member,
  detail,
  account,
}: {
  member: Member;
  detail: OrgDetail;
  account: Account;
}) {
  const org = detail.org.org_id;
  const caps = detail.capabilities;
  const person = useKnown()(member);
  const { toast } = useToastStack();
  const savedHandle = member.id?.split(":")[1]?.split(".")[0] ?? "";
  const [handle, setHandle] = useState(savedHandle);
  const [settings, setSettings] = useState({ ...member.settings });
  const [removing, setRemoving] = useState(false);
  const act = useAction(`/orgs/${org}/actions`);
  const run = (body: Record<string, unknown>, done: string) =>
    act
      .mutateAsync({ member: member.uuid, ...body })
      .then((result) => {
        toast({ type: "success", title: done });
        return result ?? true;
      })
      .catch(() => null);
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
  const silicon = member.kind === "silicon";
  return (
    <>
      <PageBar
        parent={{ label: "Members", href: orgHref(org, "members") }}
        title={person.display_name}
      />
      <Page>
        <section className={styles.section} aria-label="Account">
          <ul className={styles.rows} data-sq="surface">
            <Row
              lead={<AccountAvatar person={person} />}
              title={member.id}
              detail={
                <>
                  {silicon ? "Silicon" : "Carbon"} · Joined{" "}
                  <When value={member.joined_at} />
                </>
              }
            >
              <RoleBadges member={member} detail={detail} account={account} />
            </Row>
          </ul>
        </section>
        <Problem error={act.error} />
        <Section title="Work ID" box>
          <form
            className={styles.form}
            onSubmit={(event) => {
              event.preventDefault();
              void run(
                { action: "member_rename", handle },
                "Work handle saved",
              );
            }}
          >
            <Input
              label="Work handle"
              prefix={silicon ? "si:" : "c:"}
              suffix={`.${org}`}
              value={handle}
              onChange={(event) => setHandle(event.target.value.toLowerCase())}
              pattern="[a-z0-9_-]{3,30}"
              minLength={3}
              maxLength={30}
              required
              autoCapitalize="none"
              spellCheck={false}
              description="The previous handle stays reserved for ten days."
            />
            <Button
              type="submit"
              size="sm"
              variant="secondary"
              loading={act.isPending}
              disabled={handle === savedHandle}
            >
              Save handle
            </Button>
          </form>
        </Section>
        {silicon ? (
          <SiliconProfile
            member={member}
            pending={act.isPending}
            onSave={(body) =>
              void run(
                { action: "silicon_update", ...body },
                "Silicon profile saved",
              )
            }
          />
        ) : null}
        {!member.owner && (canAdmin || adminTeams.length) ? (
          <Section title="Role" box>
            {adminTeams.length ? (
              <Alert title="Admin through team membership" tone="info">
                {adminTeams.map((team) => team.name).join(", ")} grants this
                member org admin access. Turning off the direct Org admin role
                below does not remove that access. Change the admin team’s
                membership to remove it.
              </Alert>
            ) : null}
            {canAdmin ? (
              <div className={styles.form}>
                <Checkbox
                  label="Org admin"
                  description="Can manage members, app access and settings."
                  checked={member.admin}
                  disabled={act.isPending}
                  onCheckedChange={(on) =>
                    void run(
                      {
                        action: "admin_set",
                        admin: on === true,
                        manage_admins:
                          on === true ? member.manage_admins : false,
                      },
                      "Admin role updated",
                    )
                  }
                />
                {caps.owner && member.admin ? (
                  <Checkbox
                    label="Manage admins"
                    description="Can appoint and remove other admins."
                    checked={member.manage_admins}
                    disabled={act.isPending}
                    onCheckedChange={(on) =>
                      void run(
                        {
                          action: "admin_set",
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
          </Section>
        ) : null}
        <Section title="App access" box>
          <div className={styles.form}>
            <PolicyFields
              value={settings}
              onChange={setSettings}
              scope="member"
            />
            <Button
              size="sm"
              variant="secondary"
              loading={act.isPending}
              onClick={() =>
                void run(
                  { action: "policy_update", scope: "member", settings },
                  "App access saved",
                )
              }
            >
              Save app access
            </Button>
          </div>
        </Section>
        {silicon && canControl ? (
          <>
            <LinkSilicon org={org} member={member} />
            <RotateStk org={org} member={member} name={person.display_name} />
          </>
        ) : null}
        {caps.owner && !member.owner ? (
          <Section title="Ownership">
            <Row
              lead={
                <Tile>
                  <ShieldCheck size={16} />
                </Tile>
              }
              title="Offer ownership"
              detail="They become an owner once they accept."
            >
              <Button
                size="sm"
                variant="secondary"
                disabled={act.isPending}
                onClick={() =>
                  void run({ action: "owner_offer" }, "Ownership offer sent")
                }
              >
                Invite to become an owner
              </Button>
            </Row>
          </Section>
        ) : null}
        {!member.owner && member.uuid !== account.uuid && canControl ? (
          <Section title="Remove" tone="danger">
            <Row
              wide
              lead={
                <Tile>
                  <UserMinus size={16} />
                </Tile>
              }
              title={`Remove ${person.display_name}`}
              detail="Closes this work account and signs it out of every app."
            >
              <Button
                size="sm"
                variant="danger"
                onClick={() => setRemoving(true)}
              >
                Remove from organization
              </Button>
            </Row>
          </Section>
        ) : null}
        {member.owner ? (
          <p className={styles.help}>
            Owners can only be removed through a vote in Owners & votes.
          </p>
        ) : null}
      </Page>
      <Dialog open={removing} onOpenChange={setRemoving}>
        <DialogContent
          title={`Remove ${person.display_name}?`}
          description={`${member.id} will close and be signed out of every app. Their personal account will be kept.`}
        >
          <div className={styles.form}>
            <Problem error={act.error} />
            <div className={styles.formActions}>
              <Button variant="secondary" onClick={() => setRemoving(false)}>
                Cancel removal
              </Button>
              <Button
                variant="danger"
                loading={act.isPending}
                onClick={() =>
                  void run({ action: "member_remove" }, "Member removed").then(
                    (result) => {
                      if (result) go(orgHref(org, "members"));
                    },
                  )
                }
              >
                Remove member and close account
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
function SiliconProfile({
  member,
  pending,
  onSave,
}: {
  member: Member;
  pending: boolean;
  onSave: (body: Record<string, unknown>) => void;
}) {
  const [name, setName] = useState(member.display_name);
  const [timezone, setTimezone] = useState(member.timezone ?? "");
  const [picture, setPicture] = useState(member.pfp_url ?? "");
  return (
    <Section title="Silicon profile" box>
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          onSave({
            display_name: name,
            ...(timezone ? { timezone } : {}),
            ...(picture !== (member.pfp_url ?? "")
              ? { pfp_url: picture || null }
              : {}),
          });
        }}
      >
        <Input
          label="Silicon display name"
          value={name}
          onChange={(event) => setName(event.target.value)}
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
        <Button type="submit" size="sm" variant="secondary" loading={pending}>
          Save Silicon profile
        </Button>
      </form>
    </Section>
  );
}
function LinkSilicon({ org, member }: { org: string; member: Member }) {
  const [id, setId] = useState("");
  const [picked, setPicked] = useState<Person | null>(null);
  const exact = usePerson(id, !picked);
  const [requested, setRequested] = useState<string | null>(null);
  const act = useAction<{ request_id?: string; expires_at?: number }>(
    `/orgs/${org}/actions`,
  );
  return (
    <Section
      title="Link a personal Silicon"
      description="The personal Silicon or its Carbon custodian approves the request in Accounts. Their apps and history stay separate."
      box
    >
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          void act
            .mutateAsync({
              action: "silicon_link",
              member: member.uuid,
              target_id: id,
              target_uuid: (picked ?? exact.person)?.uuid,
            })
            .then((result) => {
              if (result?.request_id)
                setRequested(
                  result.expires_at
                    ? date(result.expires_at)
                    : "at the time shown in Accounts",
                );
            })
            .catch(() => {});
        }}
      >
        <PeoplePicker
          kind="silicon"
          personal
          selected={picked}
          label="Personal Silicon ID"
          value={id}
          onChange={(raw, person) => {
            setPicked(person ?? null);
            setId(raw.toLowerCase());
            setRequested(null);
          }}
          pattern="si:[a-z0-9_-]{3,30}"
          required
          placeholder="si:handle"
        />
        <Problem error={act.error} />
        {requested ? (
          <Alert tone="success" title="Link request sent">
            The recipient can approve it in Accounts → Your accounts. It expires{" "}
            {requested}.
          </Alert>
        ) : null}
        <Button
          type="submit"
          size="sm"
          variant="secondary"
          loading={act.isPending}
        >
          Request account link
        </Button>
      </form>
    </Section>
  );
}
function RotateStk({
  org,
  member,
  name,
}: {
  org: string;
  member: Member;
  name: string;
}) {
  const [open, setOpen] = useState(false);
  const [stk, setStk] = useState<string | null>(null);
  const [insist, setInsist] = useState(false);
  const { toast } = useToastStack();
  const act = useAction<{ stk?: string }>(`/orgs/${org}/actions`);
  // The old key stops at once, so this window stays until the new one is saved.
  const secure = act.isPending || stk !== null;
  useStayOnPage(secure);
  const close = () => {
    setOpen(false);
    setStk(null);
    setInsist(false);
    act.reset();
  };
  return (
    <Section title="Key">
      <Row
        wide
        lead={
          <Tile>
            <KeyRound size={16} />
          </Tile>
        }
        title="STK"
        detail={`The key ${name} signs in with. It is never shown again after it is made.`}
      >
        <Button size="sm" variant="secondary" onClick={() => setOpen(true)}>
          Rotate Silicon STK
        </Button>
      </Row>
      <Dialog
        open={open}
        onOpenChange={(next) => {
          if (next) return;
          if (secure) setInsist(true);
          else close();
        }}
      >
        <DialogContent
          title={stk ? "New STK" : "Rotate this Silicon’s STK?"}
          description={
            stk
              ? undefined
              : "Its current STK will stop working immediately. Update any software that uses it. The replacement is shown only once."
          }
        >
          {stk ? (
            <SavedOnce
              stk={stk}
              title="Save the new STK now"
              insist={insist}
              onSaved={close}
            >
              The old one no longer works. This replacement will not be shown
              again.
            </SavedOnce>
          ) : (
            <div className={styles.form}>
              <Problem error={act.error} />
              {insist && act.isPending ? (
                <p role="status" className={styles.help}>
                  Please wait for the rotation to finish before closing.
                </p>
              ) : null}
              <div className={styles.formActions}>
                <Button
                  variant="secondary"
                  disabled={act.isPending}
                  onClick={close}
                >
                  Keep current STK
                </Button>
                <Button
                  variant="danger"
                  loading={act.isPending}
                  onClick={() =>
                    void act
                      .mutateAsync({
                        action: "silicon_rotate",
                        member: member.uuid,
                      })
                      .then((result) => {
                        act.reset();
                        if (result.stk) {
                          setInsist(false);
                          setStk(result.stk);
                        } else {
                          close();
                          toast({
                            type: "warning",
                            title: "The STK was rotated, but no key came back",
                            description: "Rotate it again to get a new one.",
                          });
                        }
                      })
                      .catch(() => {})
                  }
                >
                  Rotate and show new STK
                </Button>
              </div>
            </div>
          )}
        </DialogContent>
      </Dialog>
    </Section>
  );
}
