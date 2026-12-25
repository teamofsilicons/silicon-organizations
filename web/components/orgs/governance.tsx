"use client";
import { useState } from "react";
import { Clock3, ShieldCheck } from "lucide-react";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { useToastStack } from "@teamofsilicons/silicon-ui/toast-stack";
import { useAction } from "@/lib/api";
import { useSavedPeople } from "@/lib/people";
import type { Account, Member, OrgDetail, Vote } from "@/lib/types";
import {
  AccountAvatar,
  Badge,
  Button,
  Checkbox,
  Lead,
  Page,
  Problem,
  Row,
  Section,
  styles,
  Tile,
  When,
} from "./parts";
import { MemberPicker, useKnown } from "./people";

function useNames(detail: OrgDetail) {
  const saved = useSavedPeople().data;
  return (uuid: string) =>
    saved?.[uuid]?.display_name ??
    detail.members.find((member) => member.uuid === uuid)?.display_name ??
    uuid;
}
/** Ownership offered to the signed-in account. It can be the only thing here for someone who is not an owner. */
export function OwnershipOffers({
  detail,
  account,
}: {
  detail: OrgDetail;
  account: Account;
}) {
  const name = useNames(detail);
  const { toast } = useToastStack();
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  const offers = detail.owner_offers.filter(
    (offer) => offer.status === "pending" && offer.member === account.uuid,
  );
  if (!offers.length) return null;
  return (
    <Section
      title="You have been invited to become an owner"
      description="Owners can manage everything, appoint other owners and vote on removals."
    >
      {offers.map((offer) => (
        <Row
          key={offer.id}
          wide
          lead={
            <Tile>
              <ShieldCheck size={16} />
            </Tile>
          }
          title={`${name(offer.offered_by)} offered you ownership of ${detail.org.name}`}
        >
          <Button
            size="sm"
            loading={act.isPending}
            onClick={() =>
              void act
                .mutateAsync({ action: "owner_accept", offer: offer.id })
                .then(() =>
                  toast({ type: "success", title: "You are now an owner" }),
                )
                .catch(() => {})
            }
          >
            Accept ownership
          </Button>
        </Row>
      ))}
      {act.error ? (
        <li>
          <Problem error={act.error} />
        </li>
      ) : null}
    </Section>
  );
}

export function Governance({
  detail,
  account,
}: {
  detail: OrgDetail;
  account: Account;
}) {
  const [target, setTarget] = useState<Member | null>(null);
  const [alsoRemove, setAlsoRemove] = useState(true);
  const [offering, setOffering] = useState("");
  const [stepDown, setStepDown] = useState(false);
  const known = useKnown();
  const name = useNames(detail);
  const { toast } = useToastStack();
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  const run = (body: Record<string, unknown>, done: string) =>
    act
      .mutateAsync(body)
      .then((result) => {
        toast({ type: "success", title: done });
        return result ?? true;
      })
      .catch(() => null);
  const owners = detail.members.filter(
    (member) => member.owner && !member.removed_at,
  );
  const owner = owners.some((member) => member.uuid === account.uuid);
  const waiting = detail.owner_offers.filter(
    (offer) => offer.status === "pending",
  );
  const alone = owners.length < 2;
  return (
    <>
      <PageBar title="Owners & votes" />
      <Page>
        <Lead>
          An organization always has 1–10 owners. Ownership changes only after a
          member accepts or an eligible removal vote passes.
        </Lead>
        <OwnershipOffers detail={detail} account={account} />
        <Problem error={act.error} />
        <Section title="Owners" count={owners.length}>
          {owners.map((member) => (
            <Row
              key={member.uuid}
              lead={<AccountAvatar person={known(member)} />}
              title={known(member).display_name}
              detail={member.id}
            >
              {member.uuid === account.uuid ? (
                <Badge size="sm" tone="blue">
                  You
                </Badge>
              ) : owner ? (
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setTarget(member);
                    setAlsoRemove(true);
                  }}
                >
                  Remove owner
                </Button>
              ) : null}
            </Row>
          ))}
          {waiting.map((offer) => (
            <Row
              key={offer.id}
              lead={
                <Tile>
                  <Clock3 size={16} />
                </Tile>
              }
              title={name(offer.member)}
              detail="Offered ownership. Waiting for them to accept."
            />
          ))}
        </Section>
        {owner ? (
          <>
            <Section title="Offer ownership" box>
              <form
                className={styles.form}
                onSubmit={(event) => {
                  event.preventDefault();
                  if (!offering) return;
                  void run(
                    { action: "owner_offer", member: offering },
                    "Ownership offer sent",
                  ).then((result) => {
                    if (result) setOffering("");
                  });
                }}
              >
                <MemberPicker
                  label="Member"
                  org={detail.org.org_id}
                  members={detail.members}
                  excludeOwners
                  value={offering}
                  onChange={setOffering}
                />
                {owners.length >= 10 ? (
                  <p className={styles.help}>
                    The organization already has ten owners.
                  </p>
                ) : null}
                <Button
                  type="submit"
                  size="sm"
                  variant="secondary"
                  disabled={!offering || owners.length >= 10}
                  loading={act.isPending}
                >
                  Invite to become an owner
                </Button>
              </form>
            </Section>
            <Section title="Removal votes">
              {detail.votes.length ? (
                detail.votes.map((vote) => (
                  <VoteRow
                    key={vote.id}
                    vote={vote}
                    owners={owners}
                    account={account}
                    name={name}
                    pending={act.isPending}
                    onAct={(body, done) => void run(body, done)}
                  />
                ))
              ) : (
                <Row title="No votes to show." />
              )}
            </Section>
            <Section title="Step down" tone="danger">
              <Row
                wide
                lead={
                  <Tile>
                    <ShieldCheck size={16} />
                  </Tile>
                }
                title="Stop being an owner"
                detail={
                  alone
                    ? "Another member has to accept ownership first."
                    : "You stay a member of the organization."
                }
              >
                <Button
                  size="sm"
                  variant="danger"
                  disabled={alone}
                  onClick={() => setStepDown(true)}
                >
                  Stop being an owner
                </Button>
              </Row>
            </Section>
          </>
        ) : null}
      </Page>
      <Dialog
        open={!!target}
        onOpenChange={(open) => {
          if (!open) setTarget(null);
        }}
      >
        <DialogContent
          title={
            owners.length === 2
              ? `Remove ${target ? known(target).display_name : "them"} as owner?`
              : "Start an owner removal vote?"
          }
          description={
            owners.length === 2
              ? "You are the only other owner, so this removal happens immediately after confirmation."
              : "Every other eligible owner will be notified and asked to vote. The owner being removed will not see the open vote. At least 75% of eligible owners must agree."
          }
        >
          <div className={styles.form}>
            <Checkbox
              label="Also remove from the org"
              checked={alsoRemove}
              onCheckedChange={(on) => setAlsoRemove(on === true)}
              description="Closes their work account and signs it out of every app when the removal passes."
            />
            <Problem error={act.error} />
            <div className={styles.formActions}>
              <Button variant="secondary" onClick={() => setTarget(null)}>
                Cancel
              </Button>
              <Button
                variant="danger"
                loading={act.isPending}
                onClick={() =>
                  void run(
                    {
                      action: "vote_start",
                      member: target?.uuid,
                      also_remove: alsoRemove,
                    },
                    owners.length === 2 ? "Owner removed" : "Vote started",
                  ).then((result) => {
                    if (result) setTarget(null);
                  })
                }
              >
                {owners.length === 2
                  ? "Remove owner"
                  : "Notify owners and start vote"}
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
      <Dialog open={stepDown} onOpenChange={setStepDown}>
        <DialogContent
          title="Stop being an owner?"
          description="You will remain a member of the organization. At least one other owner must remain."
        >
          <div className={styles.form}>
            <Problem error={act.error} />
            <div className={styles.formActions}>
              <Button variant="secondary" onClick={() => setStepDown(false)}>
                Keep ownership
              </Button>
              <Button
                variant="danger"
                disabled={alone}
                loading={act.isPending}
                onClick={() =>
                  void run(
                    { action: "owner_step_down" },
                    "You are no longer an owner",
                  ).then((result) => {
                    if (result) setStepDown(false);
                  })
                }
              >
                Step down as owner
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
function VoteRow({
  vote,
  owners,
  account,
  name,
  pending,
  onAct,
}: {
  vote: Vote;
  owners: Member[];
  account: Account;
  name: (uuid: string) => string;
  pending: boolean;
  onAct: (body: Record<string, unknown>, done: string) => void;
}) {
  const eligible = vote.electorate.filter((uuid) =>
    owners.some((member) => member.uuid === uuid),
  );
  const needed = Math.ceil(eligible.length * 0.75);
  const yes = eligible.filter((uuid) => vote.ballots[uuid] === true).length;
  const open = vote.status === "open";
  const canVote =
    open &&
    eligible.includes(account.uuid) &&
    vote.ballots[account.uuid] === undefined;
  return (
    <li className={styles.vote}>
      <div className={styles.sectionTitle}>
        <span className={styles.rowTitle}>
          Remove {name(vote.target)} as owner
        </span>
        <Badge size="sm" tone={open ? "info" : "neutral"}>
          {vote.status}
        </Badge>
      </div>
      <p className={styles.help}>
        {vote.also_remove
          ? "Also remove from the org"
          : "Keep as an org member"}{" "}
        · {yes} of {needed} yes votes needed · Expires{" "}
        <When value={vote.expires_at} />
      </p>
      <p className={styles.help}>
        {eligible
          .map(
            (uuid) =>
              `${name(uuid)}: ${
                vote.ballots[uuid] === true
                  ? "Yes"
                  : vote.ballots[uuid] === false
                    ? "No"
                    : "Has not voted"
              }`,
          )
          .join(" · ")}
      </p>
      {canVote || (open && vote.started_by === account.uuid) ? (
        <div className={styles.formActions}>
          {canVote ? (
            <>
              <Button
                size="sm"
                disabled={pending}
                onClick={() =>
                  onAct(
                    { action: "vote_cast", vote: vote.id, yes: true },
                    "You voted yes",
                  )
                }
              >
                Vote yes
              </Button>
              <Button
                size="sm"
                variant="secondary"
                disabled={pending}
                onClick={() =>
                  onAct(
                    { action: "vote_cast", vote: vote.id, yes: false },
                    "You voted no",
                  )
                }
              >
                Vote no
              </Button>
            </>
          ) : null}
          {open && vote.started_by === account.uuid ? (
            <Button
              variant="ghost"
              size="sm"
              disabled={pending}
              onClick={() =>
                onAct(
                  { action: "vote_cancel", vote: vote.id },
                  "Vote cancelled",
                )
              }
            >
              Cancel this vote
            </Button>
          ) : null}
        </div>
      ) : null}
    </li>
  );
}
