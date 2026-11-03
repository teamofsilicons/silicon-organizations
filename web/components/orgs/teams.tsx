"use client";
import { useState } from "react";
import { Plus, Layers3 } from "lucide-react";
import { Dialog, DialogContent } from "@/components/silicon-ui/dialog/dialog";
import { Textarea } from "@/components/silicon-ui/textarea/textarea";
import { useAction } from "@/lib/api";
import type { OrgDetail, Account, Team } from "@/lib/types";
import {
  Button,
  Card,
  Heading,
  Input,
  Checkbox,
  Select,
  Problem,
  Tag,
  PolicyFields,
} from "./parts";
export function Teams({
  detail,
  account,
}: {
  detail: OrgDetail;
  account: Account;
}) {
  const [creating, setCreating] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const team = detail.teams.find((item) => item.id === selected);
  return (
    <>
      <Heading
        title="Teams"
        description="Group members around the way your organization works."
      >
        {detail.capabilities.team_structure ? (
          <Button onClick={() => setCreating(true)}>
            <Plus size={16} />
            Create team
          </Button>
        ) : null}
      </Heading>
      <div className="org-grid">
        {detail.teams.map((item) => (
          <Card key={item.id}>
            <div className="org-row">
              <Layers3 size={24} />
              <div className="org-row-text">
                <h2>{item.name}</h2>
                <small>
                  {item.members.length} members · {item.admins.length} team
                  admins
                </small>
              </div>
              {item.admin_team ? <Tag>Admin team</Tag> : null}
            </div>
            <p>{item.description || "No description added."}</p>
            <Button variant="secondary" onClick={() => setSelected(item.id)}>
              Open team
            </Button>
          </Card>
        ))}
      </div>
      {!detail.teams.length ? (
        <Card>
          <p>No teams yet. Owners and authorized admins can create one.</p>
        </Card>
      ) : null}
      <Dialog open={creating} onOpenChange={setCreating}>
        <DialogContent title="Create a team">
          <CreateTeam
            org={detail.org.org_id}
            onDone={() => setCreating(false)}
          />
        </DialogContent>
      </Dialog>
      <Dialog
        open={!!team}
        onOpenChange={(open) => {
          if (!open) setSelected(null);
        }}
      >
        <DialogContent
          title={team?.name ?? "Team"}
          description={team?.description ?? undefined}
        >
          {team ? (
            <TeamDetail
              team={team}
              detail={detail}
              account={account}
              onDone={() => setSelected(null)}
            />
          ) : null}
        </DialogContent>
      </Dialog>
    </>
  );
}
function CreateTeam({ org, onDone }: { org: string; onDone: () => void }) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const act = useAction(`/orgs/${org}/actions`);
  return (
    <form
      className="org-form"
      onSubmit={(event) => {
        event.preventDefault();
        void act
          .mutateAsync({ action: "team_create", name, description })
          .then(onDone)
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
      <Button type="submit" loading={act.isPending}>
        Create team
      </Button>
    </form>
  );
}
function TeamDetail({
  team,
  detail,
  account,
  onDone,
}: {
  team: Team;
  detail: OrgDetail;
  account: Account;
  onDone: () => void;
}) {
  const caps = detail.capabilities;
  const ownTeam = team.admins.includes(account.uuid);
  const canMembers =
    (caps.team_members || ownTeam) &&
    (!team.admin_team || caps.manage_admins || caps.owner);
  const canAdmins = caps.team_admins_manage || ownTeam;
  const canSettings = caps.team_settings || ownTeam;
  const canExtra = caps.team_settings;
  const [name, setName] = useState(team.name);
  const [description, setDescription] = useState(team.description ?? "");
  const [add, setAdd] = useState("");
  const [memberNotice, setMemberNotice] = useState("");
  const [settings, setSettings] = useState({ ...team.settings });
  const [confirm, setConfirm] = useState(false);
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  const run = (body: Record<string, unknown>) =>
    act.mutateAsync({ team: team.id, ...body }).catch(() => null);
  return (
    <div className="org-form">
      <Problem error={act.error} />
      {caps.team_structure ? (
        <form
          className="org-form"
          onSubmit={(event) => {
            event.preventDefault();
            void run({ action: "team_update", name, description });
          }}
        >
          <Input
            label="Team name"
            value={name}
            onChange={(event) => setName(event.target.value)}
            required
          />
          <Textarea
            label="Description"
            value={description}
            onChange={(event) => setDescription(event.target.value)}
          />
          <Button type="submit" variant="secondary" loading={act.isPending}>
            Save team
          </Button>
        </form>
      ) : null}
      {canExtra && caps.team_settings ? (
        <Checkbox
          label="Admin team"
          description="Everyone in this team is an org admin while they are a member. Only members who can manage admins can change its membership."
          checked={team.admin_team}
          disabled={act.isPending || (!caps.owner && !caps.manage_admins)}
          onCheckedChange={(on) =>
            void run({ action: "team_update", admin_team: on === true })
          }
        />
      ) : null}
      <div>
        <h3 className="org-section-title">Members</h3>
        {detail.members
          .filter((member) => team.members.includes(member.uuid))
          .map((member) => (
            <div className="org-row" key={member.uuid}>
              <div className="org-row-text">
                <strong>{member.display_name}</strong>
                <small>{member.id}</small>
                {team.admins.includes(member.uuid) ? (
                  <Tag>Team admin</Tag>
                ) : null}
              </div>
              <div className="org-row-actions">
                {canAdmins ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={act.isPending}
                    onClick={() =>
                      void run({
                        action: "team_admin_set",
                        member: member.uuid,
                        admin: !team.admins.includes(member.uuid),
                      })
                    }
                  >
                    {team.admins.includes(member.uuid)
                      ? "Remove team admin"
                      : "Make team admin"}
                  </Button>
                ) : null}
                {canMembers ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={act.isPending}
                    onClick={() =>
                      void run({
                        action: "team_member_remove",
                        member: member.uuid,
                      })
                    }
                  >
                    Remove
                  </Button>
                ) : null}
              </div>
            </div>
          ))}
      </div>
      {canMembers ? (
        <div className="org-form">
          <Select
            label="Add an org member"
            value={add}
            onValueChange={(value) => {
              setAdd(value);
              setMemberNotice("");
            }}
            options={detail.members
              .filter(
                (member) =>
                  !member.removed_at && !team.members.includes(member.uuid),
              )
              .map((member) => ({
                value: member.uuid,
                label: `${member.display_name} · ${member.id}`,
              }))}
          />
          <Button
            variant="secondary"
            disabled={!add}
            loading={act.isPending}
            onClick={() => {
              setMemberNotice("");
              void run({ action: "team_member_add", member: add }).then(
                (result) => {
                  if (result) {
                    setAdd("");
                    setMemberNotice("Member added to the team.");
                  }
                },
              );
            }}
          >
            Add to team
          </Button>
          {memberNotice ? (
            <p role="status" className="org-help">
              {memberNotice}
            </p>
          ) : null}
        </div>
      ) : null}
      {canSettings ? (
        <fieldset>
          <legend>Team app access</legend>
          <PolicyFields
            value={settings}
            onChange={setSettings}
            scope="team"
            restrictOnly={!canExtra}
          />
          <Button
            variant="secondary"
            loading={act.isPending}
            onClick={() =>
              void run({ action: "policy_update", scope: "team", settings })
            }
          >
            Save team access
          </Button>
        </fieldset>
      ) : null}
      {caps.team_structure ? (
        <div>
          {confirm ? (
            <div className="org-form">
              <p>
                Delete this team? Members keep their org accounts. Team
                permissions and app grants will be removed.
              </p>
              <Button
                variant="danger"
                loading={act.isPending}
                onClick={() =>
                  void run({ action: "team_delete" }).then((result) => {
                    if (result) onDone();
                  })
                }
              >
                Delete team
              </Button>
              <Button variant="secondary" onClick={() => setConfirm(false)}>
                Cancel
              </Button>
            </div>
          ) : (
            <Button variant="ghost" onClick={() => setConfirm(true)}>
              Delete team
            </Button>
          )}
        </div>
      ) : null}
    </div>
  );
}
