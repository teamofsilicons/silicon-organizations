"use client";
import { useState } from "react";
import { Bot, Mail, Plus } from "lucide-react";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { SearchField } from "@teamofsilicons/silicon-ui/search-field";
import { Tabs, TabsList, TabsTrigger } from "@teamofsilicons/silicon-ui/tabs";
import { useToastStack } from "@teamofsilicons/silicon-ui/toast-stack";
import { useAction } from "@/lib/api";
import { orgHref } from "@/lib/navigation";
import {
  memberIsAdmin,
  type Account,
  type Member,
  type OrgDetail,
} from "@/lib/types";
import { AddMember } from "./add-member";
import { useStayOnPage } from "./flow";
import { MemberPage } from "./member";
import {
  AccountAvatar,
  Badge,
  Button,
  Page,
  Problem,
  Row,
  Section,
  styles,
  Tile,
  When,
} from "./parts";
import { useKnown } from "./people";

export function RoleBadges({
  member,
  detail,
  account,
}: {
  member: Member;
  detail: OrgDetail;
  account: Account;
}) {
  return (
    <>
      {member.uuid === account.uuid ? (
        <Badge size="sm" tone="blue">
          You
        </Badge>
      ) : null}
      {member.manage_admins ? <Badge size="sm">Manages admins</Badge> : null}
      {memberIsAdmin(member, detail.teams) ? (
        <Badge size="sm">
          {member.owner ? "Owner" : member.admin ? "Admin" : "Admin via team"}
        </Badge>
      ) : null}
    </>
  );
}

export function Members({
  detail,
  account,
  open,
}: {
  detail: OrgDetail;
  account: Account;
  /** The uuid of the member whose page is open. */
  open: string | null;
}) {
  const org = detail.org.org_id;
  const caps = detail.capabilities;
  const canManage = caps.owner || caps.admin;
  const canInvite = canManage || caps.team_admins.length > 0;
  const known = useKnown();
  const { toast } = useToastStack();
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("all");
  const [adding, setAdding] = useState<"carbon" | "silicon" | null>(null);
  const [busy, setBusy] = useState(false);
  const [insist, setInsist] = useState(false);
  useStayOnPage(busy);
  const action = useAction(`/orgs/${org}/actions`);

  const current = detail.members.filter((member) => !member.removed_at);
  const opened = canManage
    ? current.find((member) => member.uuid === open)
    : undefined;
  if (opened)
    return (
      <MemberPage
        key={opened.uuid}
        member={opened}
        detail={detail}
        account={account}
      />
    );

  const needle = query.trim().toLowerCase();
  const members = current.filter(
    (member) =>
      (kind === "all" || member.kind === kind) &&
      `${member.id} ${member.display_name} ${known(member).display_name}`
        .toLowerCase()
        .includes(needle),
  );
  const pending = detail.invites.filter(
    (invite) => invite.status === "pending",
  );
  const closed = detail.invites.filter((invite) => invite.status !== "pending");
  const change = (name: string, invite: string, done: string) =>
    void action
      .mutateAsync({ action: name, invite })
      .then(() => toast({ type: "success", title: done }))
      .catch(() => {});
  return (
    <>
      <PageBar
        title="Members"
        actions={
          canInvite ? (
            <>
              <Button
                size="sm"
                variant="secondary"
                aria-label="Create Silicon"
                onClick={() => setAdding("silicon")}
              >
                <Bot size={16} aria-hidden="true" />
                <span className={styles.wideOnly}>Create Silicon</span>
              </Button>
              <Button size="sm" onClick={() => setAdding("carbon")}>
                <Plus size={16} aria-hidden="true" />
                Invite Carbon
              </Button>
            </>
          ) : undefined
        }
      />
      <Page>
        <div className={styles.toolbar}>
          <SearchField
            hideLabel
            label="Search members"
            placeholder="Search name or work ID"
            value={query}
            onValueChange={setQuery}
          />
          <Tabs value={kind} onValueChange={setKind}>
            <TabsList aria-label="Show">
              <TabsTrigger value="all">Everyone</TabsTrigger>
              <TabsTrigger value="carbon">Carbons</TabsTrigger>
              <TabsTrigger value="silicon">Silicons</TabsTrigger>
            </TabsList>
          </Tabs>
        </div>
        <Problem error={action.error} />
        {canInvite && pending.length ? (
          <Section title="Waiting to join" count={pending.length}>
            {pending.map((invite) => (
              <Row
                key={invite.id}
                wide
                lead={
                  <Tile>
                    <Mail size={16} />
                  </Tile>
                }
                title={
                  invite.target_uuid
                    ? known({
                        uuid: invite.target_uuid,
                        display_name: invite.target,
                        id: null,
                      }).display_name
                    : invite.target
                }
                detail={
                  <>
                    c:{invite.handle}.{org} · Expires{" "}
                    <When value={invite.expires_at} />
                  </>
                }
              >
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={action.isPending}
                  onClick={() =>
                    change("invite_resend", invite.id, "Invitation sent again")
                  }
                >
                  Resend
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={action.isPending}
                  onClick={() =>
                    change("invite_cancel", invite.id, "Invitation cancelled")
                  }
                >
                  Cancel invite
                </Button>
              </Row>
            ))}
          </Section>
        ) : null}
        <Section title="In the organization" count={members.length}>
          {members.length ? (
            members.map((member) => (
              <Row
                key={member.uuid}
                lead={<AccountAvatar person={known(member)} />}
                title={known(member).display_name}
                detail={member.id}
                href={
                  canManage
                    ? orgHref(org, "members", { member: member.uuid })
                    : undefined
                }
              >
                <RoleBadges member={member} detail={detail} account={account} />
              </Row>
            ))
          ) : (
            <Row title="No members match your search." />
          )}
        </Section>
        {canInvite && closed.length ? (
          <Section title="Past invitations">
            {closed.map((invite) => (
              <Row
                key={invite.id}
                lead={
                  <Tile>
                    <Mail size={16} />
                  </Tile>
                }
                title={invite.target}
                detail={`c:${invite.handle}.${org}`}
              >
                <Badge size="sm">{invite.status}</Badge>
              </Row>
            ))}
          </Section>
        ) : null}
      </Page>
      <Dialog
        open={!!adding}
        onOpenChange={(next) => {
          if (next) return;
          if (busy) setInsist(true);
          else setAdding(null);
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
              insist={insist}
              onCancel={() => setAdding(null)}
              onBusy={(next) => {
                setBusy(next);
                if (!next) setInsist(false);
              }}
              onDone={(title) => {
                setBusy(false);
                setInsist(false);
                setAdding(null);
                toast({ type: "success", title });
              }}
            />
          ) : null}
        </DialogContent>
      </Dialog>
    </>
  );
}
