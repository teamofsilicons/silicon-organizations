"use client";
import { useSavedPeople } from "@/lib/people";
import { MemberPicker, MemberLabel } from "./people";
import { useState } from "react";
import { Dialog, DialogContent } from "@/components/silicon-ui/dialog/dialog";
import { useAction } from "@/lib/api";
import type { OrgDetail, Account, Member } from "@/lib/types";
import { Button, Card, Heading, Checkbox, Problem, Tag, date } from "./parts";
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
  const [offerNotice, setOfferNotice] = useState("");
  const [stepDown, setStepDown] = useState(false);
  const saved = useSavedPeople();
  const owners = detail.members.filter(
    (member) => member.owner && !member.removed_at,
  );
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  const owner = owners.some((member) => member.uuid === account.uuid);
  const run = (body: Record<string, unknown>) =>
    act.mutateAsync(body).catch(() => null);
  const name = (uuid: string) =>
    saved.data?.[uuid]?.display_name ??
    detail.members.find((member) => member.uuid === uuid)?.display_name ??
    uuid;
  return (
    <>
      <Heading
        title="Owners & votes"
        description="An organization always has 1–10 owners. Ownership changes only after a member accepts or an eligible removal vote passes."
      />
      <Problem error={act.error} />
      {detail.owner_offers
        .filter(
          (offer) =>
            offer.status === "pending" && offer.member === account.uuid,
        )
        .map((offer) => (
          <Card key={offer.id} title="You have been invited to become an owner">
            <p>
              {name(offer.offered_by)} offered you ownership of{" "}
              {detail.org.name}. Owners can manage everything, appoint other
              owners and vote on removals.
            </p>
            <Button
              loading={act.isPending}
              onClick={() =>
                void run({ action: "owner_accept", offer: offer.id })
              }
            >
              Accept ownership
            </Button>
          </Card>
        ))}
      <Card title="Owners">
        {owners.map((member) => (
          <div className="org-row" key={member.uuid}>
            <div className="org-row-text">
              <MemberLabel member={member} />
            </div>
            {member.uuid === account.uuid ? <Tag>You</Tag> : null}
            {owner && member.uuid !== account.uuid ? (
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
          </div>
        ))}
      </Card>
      {owner ? (
        <Card title="Offer ownership">
          <MemberPicker
            label="Member"
            org={detail.org.org_id}
            members={detail.members}
            excludeOwners
            value={offering}
            onChange={(value) => {
              setOffering(value);
              setOfferNotice("");
            }}
          />
          <Button
            variant="secondary"
            disabled={!offering || owners.length >= 10}
            loading={act.isPending}
            onClick={() => {
              setOfferNotice("");
              void run({ action: "owner_offer", member: offering }).then(
                (result) => {
                  if (result) {
                    setOffering("");
                    setOfferNotice("Ownership offer sent.");
                  }
                },
              );
            }}
          >
            Invite to become an owner
          </Button>
          {offerNotice ? (
            <p role="status" className="org-help">
              {offerNotice}
            </p>
          ) : null}
          {owners.length >= 10 ? (
            <p>The organization already has ten owners.</p>
          ) : null}
          {detail.owner_offers
            .filter((offer) => offer.status === "pending")
            .map((offer) => (
              <p key={offer.id} className="org-help">
                Waiting for {name(offer.member)} to accept.
              </p>
            ))}
        </Card>
      ) : null}
      {owner ? (
        <Card title="Removal votes">
          {detail.votes.length ? (
            detail.votes.map((vote) => {
              const eligible = vote.electorate.filter((uuid) =>
                owners.some((member) => member.uuid === uuid),
              );
              const needed = Math.ceil(eligible.length * 0.75);
              const yes = eligible.filter(
                (uuid) => vote.ballots[uuid] === true,
              ).length;
              return (
                <div className="org-form" key={vote.id}>
                  <div className="org-row">
                    <div className="org-row-text">
                      <strong>Remove {name(vote.target)} as owner</strong>
                      <small>
                        {vote.also_remove
                          ? "Also remove from the org"
                          : "Keep as an org member"}{" "}
                        · {vote.status}
                      </small>
                      <small>
                        {yes} of {needed} yes votes needed · Expires{" "}
                        {date(vote.expires_at)}
                      </small>
                    </div>
                    <Tag>{vote.status}</Tag>
                  </div>
                  <div className="org-tags">
                    {eligible.map((uuid) => (
                      <span key={uuid} className="org-help">
                        {name(uuid)}:{" "}
                        {vote.ballots[uuid] === true
                          ? "Yes"
                          : vote.ballots[uuid] === false
                            ? "No"
                            : "Has not voted"}
                      </span>
                    ))}
                  </div>
                  {vote.status === "open" &&
                  eligible.includes(account.uuid) &&
                  vote.ballots[account.uuid] === undefined ? (
                    <div className="org-actions">
                      <Button
                        loading={act.isPending}
                        onClick={() =>
                          void run({
                            action: "vote_cast",
                            vote: vote.id,
                            yes: true,
                          })
                        }
                      >
                        Vote yes
                      </Button>
                      <Button
                        variant="secondary"
                        loading={act.isPending}
                        onClick={() =>
                          void run({
                            action: "vote_cast",
                            vote: vote.id,
                            yes: false,
                          })
                        }
                      >
                        Vote no
                      </Button>
                    </div>
                  ) : null}
                  {vote.status === "open" &&
                  vote.started_by === account.uuid ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      loading={act.isPending}
                      onClick={() =>
                        void run({ action: "vote_cancel", vote: vote.id })
                      }
                    >
                      Cancel this vote
                    </Button>
                  ) : null}
                </div>
              );
            })
          ) : (
            <p>No votes to show.</p>
          )}
        </Card>
      ) : null}
      {owner ? (
        <div>
          <Button variant="ghost" onClick={() => setStepDown(true)}>
            Stop being an owner
          </Button>
        </div>
      ) : null}
      <Dialog
        open={!!target}
        onOpenChange={(open) => {
          if (!open) setTarget(null);
        }}
      >
        <DialogContent
          title={
            owners.length === 2
              ? `Remove ${(target && saved.data?.[target.uuid]?.display_name) ?? target?.display_name} as owner?`
              : "Start an owner removal vote?"
          }
          description={
            owners.length === 2
              ? "You are the only other owner, so this removal happens immediately after confirmation."
              : "Every other eligible owner will be notified and asked to vote. The owner being removed will not see the open vote. At least 75% of eligible owners must agree."
          }
        >
          <div className="org-form">
            <Checkbox
              label="Also remove from the org"
              checked={alsoRemove}
              onCheckedChange={(on) => setAlsoRemove(on === true)}
              description="Closes their work account and signs it out of every app when the removal passes."
            />
            <Problem error={act.error} />
            <Button
              variant="danger"
              loading={act.isPending}
              onClick={() =>
                void run({
                  action: "vote_start",
                  member: target?.uuid,
                  also_remove: alsoRemove,
                }).then((result) => {
                  if (result) setTarget(null);
                })
              }
            >
              {owners.length === 2
                ? "Remove owner"
                : "Notify owners and start vote"}
            </Button>
            <Button variant="secondary" onClick={() => setTarget(null)}>
              Cancel
            </Button>
          </div>
        </DialogContent>
      </Dialog>
      <Dialog open={stepDown} onOpenChange={setStepDown}>
        <DialogContent
          title="Stop being an owner?"
          description="You will remain a member of the organization. At least one other owner must remain."
        >
          <div className="org-form">
            <Problem error={act.error} />
            <Button
              variant="danger"
              disabled={owners.length < 2}
              loading={act.isPending}
              onClick={() =>
                void run({ action: "owner_step_down" }).then((result) => {
                  if (result) setStepDown(false);
                })
              }
            >
              Step down as owner
            </Button>
            {owners.length < 2 ? (
              <p>
                Make another member an owner and wait for them to accept first.
              </p>
            ) : null}
            <Button variant="secondary" onClick={() => setStepDown(false)}>
              Keep ownership
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
