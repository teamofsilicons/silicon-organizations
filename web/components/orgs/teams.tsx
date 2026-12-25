"use client";
import { useState } from "react";
import { Layers3, Plus, Trash2 } from "lucide-react";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import { EmptyState } from "@teamofsilicons/silicon-ui/empty-state";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { Textarea } from "@teamofsilicons/silicon-ui/textarea";
import { useToastStack } from "@teamofsilicons/silicon-ui/toast-stack";
import { useAction } from "@/lib/api";
import { go, orgHref } from "@/lib/navigation";
import type { Account, OrgDetail, Team } from "@/lib/types";
import {
  AccountAvatar,
  Badge,
  Button,
  Checkbox,
  Input,
  Lead,
  Page,
  PolicyFields,
  Problem,
  Row,
  Section,
  styles,
  Tile,
} from "./parts";
import { MemberPicker, useKnown } from "./people";

const count = (value: number, one: string) =>
  `${value} ${one}${value === 1 ? "" : "s"}`;

export function Teams({
  detail,
  account,
  open,
}: {
  detail: OrgDetail;
  account: Account;
  /** The id of the team whose page is open. */
  open: string | null;
}) {
  const [creating, setCreating] = useState(false);
  const org = detail.org.org_id;
  const canCreate = detail.capabilities.team_structure;
  const team = detail.teams.find((item) => item.id === open);
  if (team)
    return (
      <TeamPage key={team.id} team={team} detail={detail} account={account} />
    );
  return (
    <>
      <PageBar
        title="Teams"
        actions={
          canCreate ? (
            <Button size="sm" onClick={() => setCreating(true)}>
              <Plus size={16} aria-hidden="true" />
              Create team
            </Button>
          ) : undefined
        }
      />
      <Page>
        <Lead>Group members around the way your organization works.</Lead>
        {detail.teams.length ? (
          <section className={styles.section} aria-label="Teams">
            <ul className={styles.rows} data-sq="surface">
              {detail.teams.map((item) => (
                <Row
                  key={item.id}
                  lead={
                    <Tile>
                      <Layers3 size={16} />
                    </Tile>
                  }
                  title={item.name}
                  detail={[
                    count(item.members.length, "member"),
                    item.description,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  href={orgHref(org, "teams", { team: item.id })}
                >
                  {item.admin_team ? <Badge size="sm">Admin team</Badge> : null}
                </Row>
              ))}
            </ul>
          </section>
        ) : (
          <EmptyState
            className={styles.empty}
            icon={<Layers3 size={22} aria-hidden="true" />}
            title="No teams yet"
            description="Owners and authorized admins can create one."
            action={
              canCreate ? (
                <Button onClick={() => setCreating(true)}>Create team</Button>
              ) : undefined
            }
          />
        )}
      </Page>
      <Dialog open={creating} onOpenChange={setCreating}>
        <DialogContent title="Create a team">
          <CreateTeam org={org} onDone={() => setCreating(false)} />
        </DialogContent>
      </Dialog>
    </>
  );
}
function CreateTeam({ org, onDone }: { org: string; onDone: () => void }) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const { toast } = useToastStack();
  const act = useAction(`/orgs/${org}/actions`);
  return (
    <form
      className={styles.form}
      onSubmit={(event) => {
        event.preventDefault();
        void act
          .mutateAsync({ action: "team_create", name, description })
          .then(() => {
            toast({ type: "success", title: "Team created" });
            onDone();
          })
          .catch(() => {});
      }}
    >
      <Input
        label="Team name"
        value={name}
        onChange={(event) => setName(event.target.value)}
        required
        maxLength={100}
      />
      <Textarea
        label="Description (optional)"
        value={description}
        onChange={(event) => setDescription(event.target.value)}
        maxLength={1000}
      />
      <Problem error={act.error} />
      <div className={styles.formActions}>
        <Button type="submit" loading={act.isPending}>
          Create team
        </Button>
      </div>
    </form>
  );
}
function TeamPage({
  team,
  detail,
  account,
}: {
  team: Team;
  detail: OrgDetail;
  account: Account;
}) {
  const org = detail.org.org_id;
  const caps = detail.capabilities;
  const known = useKnown();
  const { toast } = useToastStack();
  const ownTeam = team.admins.includes(account.uuid);
  const canMembers =
    (caps.team_members || ownTeam) &&
    (!team.admin_team || caps.manage_admins || caps.owner);
  const canAdmins = caps.team_admins_manage || ownTeam;
  const canSettings = caps.team_settings || ownTeam;
  const [name, setName] = useState(team.name);
  const [description, setDescription] = useState(team.description ?? "");
  const [add, setAdd] = useState("");
  const [settings, setSettings] = useState({ ...team.settings });
  const [deleting, setDeleting] = useState(false);
  const act = useAction(`/orgs/${org}/actions`);
  const run = (body: Record<string, unknown>, done: string) =>
    act
      .mutateAsync({ team: team.id, ...body })
      .then((result) => {
        toast({ type: "success", title: done });
        return result ?? true;
      })
      .catch(() => null);
  const members = detail.members.filter((member) =>
    team.members.includes(member.uuid),
  );
  return (
    <>
      <PageBar
        parent={{ label: "Teams", href: orgHref(org, "teams") }}
        title={team.name}
      />
      <Page>
        {team.description ? <Lead>{team.description}</Lead> : null}
        <Problem error={act.error} />
        <Section title="Members" count={members.length}>
          {members.length ? (
            members.map((member) => {
              const isAdmin = team.admins.includes(member.uuid);
              return (
                <Row
                  key={member.uuid}
                  wide={canAdmins || canMembers}
                  lead={<AccountAvatar person={known(member)} />}
                  title={known(member).display_name}
                  detail={member.id}
                >
                  {isAdmin ? <Badge size="sm">Team admin</Badge> : null}
                  {canAdmins ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      disabled={act.isPending}
                      onClick={() =>
                        void run(
                          {
                            action: "team_admin_set",
                            member: member.uuid,
                            admin: !isAdmin,
                          },
                          "Team admins updated",
                        )
                      }
                    >
                      {isAdmin ? "Remove team admin" : "Make team admin"}
                    </Button>
                  ) : null}
                  {canMembers ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      disabled={act.isPending}
                      aria-label={`Remove ${known(member).display_name}`}
                      onClick={() =>
                        void run(
                          { action: "team_member_remove", member: member.uuid },
                          "Member removed from the team",
                        )
                      }
                    >
                      Remove
                    </Button>
                  ) : null}
                </Row>
              );
            })
          ) : (
            <Row title="No one is in this team yet." />
          )}
        </Section>
        {canMembers ? (
          <Section title="Add a member" box>
            <form
              className={styles.form}
              onSubmit={(event) => {
                event.preventDefault();
                if (!add) return;
                void run(
                  { action: "team_member_add", member: add },
                  "Member added to the team",
                ).then((result) => {
                  if (result) setAdd("");
                });
              }}
            >
              <MemberPicker
                label="Add an org member"
                org={org}
                members={detail.members}
                value={add}
                excludeTeam={team.id}
                onChange={setAdd}
              />
              <Button
                type="submit"
                size="sm"
                variant="secondary"
                disabled={!add}
                loading={act.isPending}
              >
                Add to team
              </Button>
            </form>
          </Section>
        ) : null}
        {caps.team_structure || caps.team_settings ? (
          <Section title="About this team" box>
            {caps.team_structure ? (
              <form
                className={styles.form}
                onSubmit={(event) => {
                  event.preventDefault();
                  void run(
                    { action: "team_update", name, description },
                    "Team saved",
                  );
                }}
              >
                <Input
                  label="Team name"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  required
                  maxLength={100}
                />
                <Textarea
                  label="Description"
                  value={description}
                  onChange={(event) => setDescription(event.target.value)}
                  maxLength={1000}
                />
                <Button
                  type="submit"
                  size="sm"
                  variant="secondary"
                  loading={act.isPending}
                  disabled={
                    name === team.name &&
                    description === (team.description ?? "")
                  }
                >
                  Save team
                </Button>
              </form>
            ) : null}
            {caps.team_settings ? (
              <Checkbox
                label="Admin team"
                description="Everyone in this team is an org admin while they are a member. Only members who can manage admins can change its membership."
                checked={team.admin_team}
                disabled={act.isPending || (!caps.owner && !caps.manage_admins)}
                onCheckedChange={(on) =>
                  void run(
                    { action: "team_update", admin_team: on === true },
                    on === true
                      ? "This is now an admin team"
                      : "This is no longer an admin team",
                  )
                }
              />
            ) : null}
          </Section>
        ) : null}
        {canSettings ? (
          <Section title="App access" box>
            <div className={styles.form}>
              <PolicyFields
                value={settings}
                onChange={setSettings}
                scope="team"
                restrictOnly={!caps.team_settings}
              />
              <Button
                size="sm"
                variant="secondary"
                loading={act.isPending}
                onClick={() =>
                  void run(
                    { action: "policy_update", scope: "team", settings },
                    "Team access saved",
                  )
                }
              >
                Save team access
              </Button>
            </div>
          </Section>
        ) : null}
        {caps.team_structure ? (
          <Section title="Delete" tone="danger">
            <Row
              wide
              lead={
                <Tile>
                  <Trash2 size={16} />
                </Tile>
              }
              title={`Delete ${team.name}`}
              detail="Its members keep their org accounts."
            >
              <Button
                size="sm"
                variant="danger"
                onClick={() => setDeleting(true)}
              >
                Delete team
              </Button>
            </Row>
          </Section>
        ) : null}
      </Page>
      <Dialog open={deleting} onOpenChange={setDeleting}>
        <DialogContent
          title={`Delete ${team.name}?`}
          description="Members keep their org accounts. Team permissions and app grants will be removed."
        >
          <div className={styles.form}>
            <Problem error={act.error} />
            <div className={styles.formActions}>
              <Button variant="secondary" onClick={() => setDeleting(false)}>
                Cancel
              </Button>
              <Button
                variant="danger"
                loading={act.isPending}
                onClick={() =>
                  void run({ action: "team_delete" }, "Team deleted").then(
                    (result) => {
                      if (result) go(orgHref(org, "teams"));
                    },
                  )
                }
              >
                Delete team
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
