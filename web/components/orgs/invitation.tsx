"use client";
import Link from "next/link";
import Image from "next/image";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Dialog, DialogContent } from "@/components/silicon-ui/dialog/dialog";
import { api, useAction, useMe } from "@/lib/api";
import {
  ActionLink,
  Alert,
  Button,
  Card,
  Heading,
  Problem,
  date,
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
  const switchUrl = `/auth/start?switch=1&return_to=${encodeURIComponent(`/invites/${id}`)}`;
  const available = data?.status === "pending" && data.expires_at * 1000 > now;
  return (
    <main className="org-landing org-invitation">
      <Link className="org-brand" href="/">
        Silicon Organizations
      </Link>
      <div className="org-hero">
        <Heading
          title={data ? `Join ${data.org_name}` : "Organization invitation"}
          description="A separate work account, just for this organization."
        />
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
        ) : data ? (
          <Card>
            {data.logo_url ? (
              <Image
                className="org-logo"
                src={data.logo_url}
                width={38}
                height={38}
                alt=""
                unoptimized
              />
            ) : null}
            <p>
              Your work account will be{" "}
              <strong>
                c:{data.handle}.{data.org_id}
              </strong>
              .
            </p>
            <p className="org-help">
              This account belongs to {data.org_name}. The organization controls
              its app access and sees its work activity. Your personal account
              and other organizations remain separate.
            </p>
            {me.data ? (
              <div className="org-form">
                <p>
                  Signed in as <strong>{me.data.account.id}</strong>.
                </p>
                <a href={switchUrl}>Switch to the invited account →</a>
              </div>
            ) : null}
            <p className="org-help">
              Invitation {data.status} · Expires {date(data.expires_at)}
            </p>
            <Problem error={accept.error ?? decline.error} />
            {decline.isSuccess ? (
              <p>You declined this invitation.</p>
            ) : available ? (
              me.data && data.can_accept === false ? (
                <div className="org-form">
                  <Alert tone="info" title="Use the invited account">
                    This invitation is for a different account. Sign in with the
                    invited Carbon account to review and accept its work
                    account.
                  </Alert>
                  <ActionLink href={switchUrl}>
                    Sign in with the invited account
                  </ActionLink>
                </div>
              ) : me.data ? (
                <div className="org-actions">
                  <Button onClick={() => setConfirm(true)}>
                    Accept invitation
                  </Button>
                  <Button variant="ghost" onClick={() => setDeclining(true)}>
                    Decline
                  </Button>
                </div>
              ) : (
                <div className="org-form">
                  <ActionLink
                    href={`/auth/start?return_to=${encodeURIComponent(`/invites/${id}`)}`}
                  >
                    Sign in to accept
                  </ActionLink>
                  {data.acceptance_url ? (
                    <a href={data.acceptance_url}>
                      Continue with the invited email or account →
                    </a>
                  ) : null}
                </div>
              )
            ) : (
              <div className="org-form">
                <p>
                  This invitation is no longer open. Ask an org owner or admin
                  to send another.
                </p>
                {data.status === "accepted" ? (
                  <ActionLink
                    href={`/auth/start?return_to=${encodeURIComponent(`/?org=${data.org_id}`)}`}
                  >
                    Sign in to your work account
                  </ActionLink>
                ) : null}
              </div>
            )}
          </Card>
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
          <div className="org-form">
            <p>Signed in as {me.data?.account.id}.</p>
            <p className="org-help">
              Use the account that was invited. If this is a different account,{" "}
              <a href={switchUrl}>switch accounts first</a>.
            </p>
            <Problem error={accept.error} />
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
                          : `/auth/start?return_to=${encodeURIComponent(`/?org=${result.org_id}`)}`,
                        window.location.origin,
                      ).toString(),
                    ),
                  )
                  .catch(() => {})
              }
            >
              Accept and link work account
            </Button>
            <Button variant="secondary" onClick={() => setConfirm(false)}>
              Cancel
            </Button>
          </div>
        </DialogContent>
      </Dialog>
      <Dialog open={declining} onOpenChange={setDeclining}>
        <DialogContent title="Decline this invitation?">
          <div className="org-form">
            <Problem error={decline.error} />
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
            <Button variant="secondary" onClick={() => setDeclining(false)}>
              Keep invitation
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </main>
  );
}
