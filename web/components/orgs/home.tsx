"use client";
import { Building2, Check, Copy, Mail, Plus } from "lucide-react";
import { EmptyState } from "@teamofsilicons/silicon-ui/empty-state";
import { useCopyFeedback } from "@teamofsilicons/silicon-ui/lib/use-copy-feedback";
import { orgHref } from "@/lib/navigation";
import { orgOf, type Me, type OrgSummary } from "@/lib/types";
import {
  AccountAvatar,
  Badge,
  Button,
  ButtonLink,
  markColours,
  OrgMark,
  Page,
  Row,
  Section,
  styles,
  Tile,
} from "./parts";

export function Home({ me, onCreate }: { me: Me; onCreate: () => void }) {
  const { account, organizations, invites } = me;
  const work = orgOf(account);
  const first = account.display_name.trim().split(/\s+/)[0];
  return (
    <Page>
      <section className={styles.identity} aria-label="Your account">
        <AccountAvatar person={account} size="xl" />
        <div>
          <h1>Welcome, {first || account.id}</h1>
          {account.id ? <IdChip id={account.id} /> : null}
          {work ? (
            <p className={styles.since}>
              Work account at{" "}
              {organizations.find((org) => org.org_id === work)?.name ?? work}
            </p>
          ) : null}
        </div>
      </section>
      {invites.length ? (
        <Section title="Invitations" count={invites.length}>
          {invites.map((invite) => (
            <Row
              key={invite.id}
              lead={
                <Tile>
                  <Mail size={16} />
                </Tile>
              }
              title={
                invite.org_name ?? invite.org_id ?? "Organization invitation"
              }
              detail={`You would join as c:${invite.handle}.${invite.org_id}`}
            >
              <ButtonLink
                size="sm"
                variant="secondary"
                href={`/invites/${encodeURIComponent(invite.id)}`}
              >
                Review invite
              </ButtonLink>
            </Row>
          ))}
        </Section>
      ) : null}
      <section className={styles.section} aria-labelledby="your-organizations">
        <div className={styles.sectionHead}>
          <div className={styles.sectionTitle}>
            <h2 id="your-organizations">Your organizations</h2>
          </div>
          {work ? (
            <p className={styles.description}>
              You are using a work account. Switch to your personal account to
              create an organization.
            </p>
          ) : null}
        </div>
        {organizations.length ? (
          <ul className={styles.cards}>
            {organizations.map((org) => (
              <li key={`${org.org_id}:${org.work_account?.uuid ?? ""}`}>
                <OrgCard org={org} />
              </li>
            ))}
            {!work ? (
              <li>
                <button
                  type="button"
                  data-sq="surface"
                  className={styles.card}
                  aria-label="Create an org"
                  onClick={onCreate}
                >
                  <span className={styles.cardArt} data-plain="">
                    <Plus size={28} strokeWidth={1.6} aria-hidden="true" />
                  </span>
                  <span className={styles.cardWords}>
                    <span className={styles.cardName}>
                      <span>Create an org</span>
                    </span>
                    <small>For your people and Silicons</small>
                  </span>
                </button>
              </li>
            ) : null}
          </ul>
        ) : (
          <EmptyState
            className={styles.empty}
            icon={<Building2 size={22} aria-hidden="true" />}
            title="Your organizations start here"
            description="Create an organization from your personal account, or accept an invitation to join one."
            action={
              !work ? (
                <Button onClick={onCreate}>Create an org</Button>
              ) : undefined
            }
          />
        )}
      </section>
    </Page>
  );
}
function OrgCard({ org }: { org: OrgSummary }) {
  return (
    <a
      href={orgHref(org.org_id)}
      data-sq="surface"
      className={styles.card}
      style={markColours(org.org_id)}
    >
      <span className={styles.cardArt}>
        <OrgMark org={org} size={48} />
      </span>
      <span className={styles.cardWords}>
        <span className={styles.cardName}>
          <span>{org.name}</span>
          {org.owner || org.admin ? (
            <Badge size="sm">{org.owner ? "Owner" : "Admin"}</Badge>
          ) : null}
        </span>
        <small>{org.work_account?.id ?? org.org_id}</small>
      </span>
    </a>
  );
}
/** The account's id; a press copies it. */
function IdChip({ id }: { id: string }) {
  const { state, copy } = useCopyFeedback();
  return (
    <Button
      variant="soft"
      size="xs"
      className={styles.chip}
      aria-label={`Copy ${id}`}
      onClick={() => void copy(id)}
    >
      {id}
      {state === "copied" ? (
        <Check size={12} aria-hidden="true" />
      ) : (
        <Copy size={12} aria-hidden="true" />
      )}
    </Button>
  );
}
