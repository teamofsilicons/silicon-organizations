"use client";
import { useState } from "react";
import { Layers3, ShieldCheck, Users, LogOut } from "lucide-react";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { useAction } from "@/lib/api";
import { orgHref } from "@/lib/navigation";
import {
  memberIsAdmin,
  orgOf,
  type Account,
  type OrgDetail,
} from "@/lib/types";
import { OwnershipOffers } from "./governance";
import {
  AccountAvatar,
  Badge,
  Button,
  ButtonLink,
  Page,
  Problem,
  Row,
  Section,
  styles,
  Tile,
} from "./parts";
import { useKnown } from "./people";

export function Overview({
  detail,
  account,
}: {
  detail: OrgDetail;
  account: Account;
}) {
  const known = useKnown();
  const org = detail.org.org_id;
  const caps = detail.capabilities;
  const members = detail.members.filter((member) => !member.removed_at);
  const owners = members.filter((member) => member.owner);
  const admins = members
    .filter((member) => memberIsAdmin(member, detail.teams))
    .sort((a, b) => Number(b.owner) - Number(a.owner));
  const teams = detail.teams.filter((team) =>
    team.members.includes(account.uuid),
  );
  const stats = [
    {
      label: "Members",
      value: members.length,
      icon: Users,
      href: orgHref(org, "members"),
    },
    {
      label: "Teams",
      value: detail.teams.length,
      icon: Layers3,
      href: orgHref(org, "teams"),
    },
    {
      label: "Owners",
      value: owners.length,
      icon: ShieldCheck,
      href: orgHref(org, caps.owner ? "governance" : "members"),
    },
  ];
  return (
    <>
      <PageBar title={detail.org.name} />
      <Page>
        <OwnershipOffers detail={detail} account={account} />
        {orgOf(account) !== org ? (
          <Section title="Use your work account">
            <Row
              title={`Switch to your ${detail.org.name} work account to manage this organization.`}
            >
              <ButtonLink
                size="sm"
                href={`/auth/start?return_to=${encodeURIComponent(orgHref(org))}`}
              >
                Choose your work account
              </ButtonLink>
            </Row>
          </Section>
        ) : null}
        <section className={styles.section} aria-label="At a glance">
          <ul className={styles.cards} data-stats="">
            {stats.map((stat) => (
              <li key={stat.label}>
                <a
                  href={stat.href}
                  data-sq="surface"
                  className={`${styles.card} ${styles.stat}`}
                >
                  <span>
                    <strong>{stat.value}</strong>
                    <span>{stat.label}</span>
                  </span>
                  <stat.icon
                    size={18}
                    className={styles.chevron}
                    aria-hidden="true"
                  />
                </a>
              </li>
            ))}
          </ul>
        </section>
        <Section title="Owners & admins">
          {admins.map((member) => (
            <Row
              key={member.uuid}
              lead={<AccountAvatar person={known(member)} />}
              title={known(member).display_name}
              detail={member.id}
              href={
                caps.owner || caps.admin
                  ? orgHref(org, "members", { member: member.uuid })
                  : undefined
              }
            >
              <Badge size="sm">
                {member.owner
                  ? "Owner"
                  : member.admin
                    ? "Admin"
                    : "Admin via team"}
              </Badge>
            </Row>
          ))}
        </Section>
        <Section title="Your teams">
          {teams.length ? (
            teams.map((team) => (
              <Row
                key={team.id}
                lead={
                  <Tile>
                    <Layers3 size={16} />
                  </Tile>
                }
                title={team.name}
                detail={team.description}
                href={orgHref(org, "teams", { team: team.id })}
              >
                {team.admins.includes(account.uuid) ? (
                  <Badge size="sm">Team admin</Badge>
                ) : null}
              </Row>
            ))
          ) : (
            <Row title="You are not in any teams yet." />
          )}
        </Section>
        {members.some((member) => member.uuid === account.uuid) ? (
          <Leave org={org} name={detail.org.name} />
        ) : null}
      </Page>
    </>
  );
}
function Leave({ org, name }: { org: string; name: string }) {
  const [confirm, setConfirm] = useState(false);
  const act = useAction(`/orgs/${org}/actions`);
  return (
    <Section title="Leave" tone="danger">
      <Row
        lead={
          <Tile>
            <LogOut size={16} />
          </Tile>
        }
        title={`Leave ${name}`}
        detail="Closes your work account here."
      >
        <Button variant="danger" size="sm" onClick={() => setConfirm(true)}>
          Leave organization
        </Button>
      </Row>
      <Dialog open={confirm} onOpenChange={setConfirm}>
        <DialogContent
          title="Leave this organization?"
          description="Your work account will close and be signed out of every app. Your personal account stays as it is. The last owner cannot leave."
        >
          <div className={styles.form}>
            <Problem error={act.error} />
            <div className={styles.formActions}>
              <Button variant="secondary" onClick={() => setConfirm(false)}>
                Keep my membership
              </Button>
              <Button
                variant="danger"
                loading={act.isPending}
                onClick={() =>
                  void act
                    .mutateAsync({ action: "leave" })
                    .then(() =>
                      window.location.assign(
                        new URL(
                          "/auth/start",
                          window.location.origin,
                        ).toString(),
                      ),
                    )
                    .catch(() => {})
                }
              >
                Leave and close work account
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </Section>
  );
}
