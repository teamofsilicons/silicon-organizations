"use client";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import { Mark } from "@/components/mark";
import { api, useAction, useMe } from "@/lib/api";
import { homeHref } from "@/lib/navigation";
import {
  Alert,
  Button,
  ButtonLink,
  Expiry,
  OrgMark,
  Problem,
  styles,
} from "./parts";
interface Invite {
  id: string;
  org_id: string;
  org_name: string;
  logo_url: string | null;
  handle: string;
  status: string;
  expires_at: number;
  acceptance_url: string | null;
  linking_notice: string | null;
  can_accept?: boolean | null;
}
const signIn = (returnTo: string) =>
  `/auth/start?return_to=${encodeURIComponent(returnTo)}`;
export function Invitation({ id, outcome }: { id: string; outcome?: string }) {
  const invite = useQuery({
    queryKey: ["invite", id],
    queryFn: () => api<Invite>(`/invites/${encodeURIComponent(id)}`),
    retry: false,
  });
  const me = useMe();
  const [confirm, setConfirm] = useState(false);
  const [declining, setDeclining] = useState(false);
  const accept = useAction<{
    org_id: string;
    switch_account_required?: boolean;
  }>(`/invites/${encodeURIComponent(id)}/accept`);
  const decline = useAction(`/invites/${encodeURIComponent(id)}/decline`);
  const [now] = useState(() => Date.now());
  const data = invite.data;
  const here = `/invites/${id}`;
  const switchUrl = `/auth/start?switch=1&return_to=${encodeURIComponent(here)}`;
  const available = data?.status === "pending" && data.expires_at * 1000 > now;
  return (
    <main className={`${styles.center} ${styles.invitation}`}>
      <a href={homeHref} className={styles.brand} data-sq="surface">
        <Mark />
        <span>
          Silicon <b>Organizations</b>
        </span>
      </a>
      <div className={styles.notice} data-sq="surface">
        {data ? (
          <OrgMark org={{ ...data, name: data.org_name }} size={56} />
        ) : null}
        <h1>{data ? `Join ${data.org_name}` : "Organization invitation"}</h1>
        {outcome === "failed" || outcome === "unavailable" ? (
          <Alert tone="warning" title="Invitation acceptance could not finish">
            Return to the Accounts verification page and use Continue to
            organization to retry. If this invitation has already been accepted,
            sign in with your work account.
          </Alert>
        ) : null}
        <Problem error={invite.error} />
        {!data && !invite.error ? (
          <p role="status">Loading invitation…</p>
        ) : null}
        {data ? (
          <>
            <p>
              Your work account will be{" "}
              <strong>
                c:{data.handle}.{data.org_id}
              </strong>
              . {data.org_name} controls its app access and sees its work
              activity. Your personal account and other organizations stay
              separate.
            </p>
            {me.data ? (
              <p className={styles.help}>
                Signed in as {me.data.account.id}.{" "}
                <a href={switchUrl}>Switch to the invited account →</a>
              </p>
            ) : null}
            <Problem error={accept.error ?? decline.error} />
            {decline.isSuccess ? (
              <p role="status">You declined this invitation.</p>
            ) : !available ? (
              <>
                <p>
                  This invitation is no longer open. Ask an org owner or admin
                  to send another.
                </p>
                {data.status === "accepted" ? (
                  <ButtonLink href={signIn(`/?org=${data.org_id}`)}>
                    Sign in to your work account
                  </ButtonLink>
                ) : null}
              </>
            ) : !me.data ? (
              <>
                <ButtonLink href={signIn(here)}>Sign in to accept</ButtonLink>
                {data.acceptance_url ? (
                  <a href={data.acceptance_url}>
                    Continue with the invited email or account →
                  </a>
                ) : null}
              </>
            ) : data.can_accept === false ? (
              <>
                <Alert tone="info" title="Use the invited account">
                  This invitation is for a different account. Sign in with the
                  invited Carbon account to review and accept its work account.
                </Alert>
                <ButtonLink href={switchUrl}>
                  Sign in with the invited account
                </ButtonLink>
              </>
            ) : (
              <div className={styles.formActions}>
                <Button onClick={() => setConfirm(true)}>
                  Accept invitation
                </Button>
                <Button variant="ghost" onClick={() => setDeclining(true)}>
                  Decline
                </Button>
              </div>
            )}
            <p className={styles.help}>
              Invitation {data.status} · <Expiry value={data.expires_at} />
            </p>
          </>
        ) : null}
      </div>
      <Dialog open={confirm} onOpenChange={setConfirm}>
        <DialogContent
          title="Link your new work account?"
          description={
            data?.linking_notice ||
            "After the invited account is verified, your new work account will be linked to it. You can sign in once and choose either. Their apps, history and details stay separate."
          }
        >
          <div className={styles.form}>
            <p className={styles.help}>
              Signed in as {me.data?.account.id}. Use the account that was
              invited. If this is a different account,{" "}
              <a href={switchUrl}>switch accounts first</a>.
            </p>
            <Problem error={accept.error} />
            <div className={styles.formActions}>
              <Button variant="secondary" onClick={() => setConfirm(false)}>
                Cancel
              </Button>
              <Button
                loading={accept.isPending}
                onClick={() =>
                  void accept
                    .mutateAsync({ confirm_link: true })
                    .then((result) =>
                      window.location.assign(
                        new URL(
                          result.switch_account_required === false
                            ? `/?org=${encodeURIComponent(result.org_id)}`
                            : signIn(`/?org=${result.org_id}`),
                          window.location.origin,
                        ).toString(),
                      ),
                    )
                    .catch(() => {})
                }
              >
                Accept and link work account
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
      <Dialog open={declining} onOpenChange={setDeclining}>
        <DialogContent title="Decline this invitation?">
          <div className={styles.form}>
            <Problem error={decline.error} />
            <div className={styles.formActions}>
              <Button variant="secondary" onClick={() => setDeclining(false)}>
                Keep invitation
              </Button>
              <Button
                variant="danger"
                loading={decline.isPending}
                onClick={() =>
                  void decline
                    .mutateAsync({})
                    .then(() => setDeclining(false))
                    .catch(() => {})
                }
              >
                Decline invitation
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </main>
  );
}
