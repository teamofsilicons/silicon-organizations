"use client";
import Link from "next/link";
import Image from "next/image";
import { useState, useSyncExternalStore } from "react";
import {
  Building2,
  Users,
  Layers3,
  ShieldCheck,
  ScrollText,
  Settings2,
  ArrowUpRight,
  HelpCircle,
  Plus,
  Mail,
} from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { api, useMe, useOrganization, useAction, ApiError } from "@/lib/api";
import { memberIsAdmin, orgOf, type Organization } from "@/lib/types";
import { Dialog, DialogContent } from "@/components/silicon-ui/dialog/dialog";
import {
  ActionLink,
  Alert,
  Button,
  Card,
  Heading,
  Empty,
  Input,
  Problem,
  Tag,
} from "./parts";
import { Members } from "./members";
import { Teams } from "./teams";
import { Governance } from "./governance";
import { AccessSettings, GeneralSettings } from "./settings";
import { Logs } from "./logs";
import { Report } from "./report";
const subscribe = (cb: () => void) => {
  window.addEventListener("popstate", cb);
  return () => window.removeEventListener("popstate", cb);
};
const locationSnapshot = () => window.location.search;
export function Workspace() {
  const query = useSyncExternalStore(subscribe, locationSnapshot, () => "");
  const params = new URLSearchParams(query);
  const selected = params.get("org");
  const [tab, setTab] = useState("overview");
  const [creating, setCreating] = useState(false);
  const [reporting, setReporting] = useState(false);
  const me = useMe();
  const detail = useOrganization(selected);
  const open = (org: string | null) => {
    const url = new URL(window.location.href);
    if (org) url.searchParams.set("org", org);
    else url.searchParams.delete("org");
    window.history.pushState(null, "", url);
    window.dispatchEvent(new PopStateEvent("popstate"));
    setTab("overview");
  };
  if (me.error instanceof ApiError && me.error.status === 401)
    return <Landing reason={params.get("signin")} />;
  if (!me.data)
    return (
      <div className="org-landing">
        <Brand />
        <div className="org-hero">
          {me.error ? (
            <>
              <Problem error={me.error} />
              <Button onClick={() => void me.refetch()}>Try again</Button>
            </>
          ) : (
            <p role="status">Opening your organizations…</p>
          )}
        </div>
      </div>
    );
  const account = me.data.account;
  const org = detail.data?.org;
  const work = orgOf(account);
  const caps = detail.data?.capabilities;
  const nav = [
    { id: "overview", label: "Overview", icon: Building2 },
    { id: "members", label: "Members", icon: Users },
    { id: "teams", label: "Teams", icon: Layers3 },
    ...(caps?.owner
      ? [{ id: "governance", label: "Owners & votes", icon: ShieldCheck }]
      : []),
    ...(caps?.admin || caps?.owner
      ? [{ id: "access", label: "App access", icon: ShieldCheck }]
      : []),
    ...(caps?.admin || caps?.owner || caps?.team_admins.length
      ? [{ id: "logs", label: "Activity log", icon: ScrollText }]
      : []),
    ...(caps?.admin || caps?.owner
      ? [{ id: "settings", label: "Settings", icon: Settings2 }]
      : []),
  ];
  return (
    <div className="org-shell">
      <aside className="org-sidebar">
        <Brand />
        <nav aria-label="Organization navigation">
          {selected ? (
            nav.map((item) => (
              <Button
                key={item.id}
                variant="ghost"
                aria-current={tab === item.id ? "page" : undefined}
                onClick={() => setTab(item.id)}
              >
                <item.icon size={17} />
                {item.label}
              </Button>
            ))
          ) : (
            <Button variant="ghost" aria-current="page">
              <Building2 size={17} />
              Your organizations
            </Button>
          )}
        </nav>
        <div className="org-sidebar-foot">
          <Button variant="ghost" size="sm" onClick={() => open(null)}>
            All organizations
          </Button>
          <Link href="/docs">
            Documentation <ArrowUpRight size={12} />
          </Link>
          <Button variant="ghost" size="sm" onClick={() => setReporting(true)}>
            <HelpCircle size={15} />
            Report a problem
          </Button>
          <span>
            Silicon Organizations
            <br />
            Your work belongs here.
          </span>
        </div>
      </aside>
      <main className="org-main" id="main">
        <header className="org-topbar">
          <div>
            <strong>{org?.name ?? "Your organizations"}</strong>
            <small>{account.id}</small>
          </div>
          <div className="org-topbar-actions">
            <a
              href={`/auth/start?return_to=${encodeURIComponent(query ? `/${query}` : "/")}`}
            >
              Switch account
            </a>
            <form action="/auth/sign-out" method="post">
              <Button type="submit" variant="ghost" size="sm">
                Sign out
              </Button>
            </form>
          </div>
        </header>
        <div className="org-content">
          {!selected ? (
            <>
              <Heading
                title="A place for your organization"
                description="Manage your people, organize teams, and choose the apps your work accounts can use."
                eyebrow="Your workspace"
              >
                {!work ? (
                  <Button onClick={() => setCreating(true)}>
                    <Plus size={16} />
                    Create an org
                  </Button>
                ) : null}
              </Heading>
              {work ? (
                <Card>
                  <p>
                    You are using a work account. Switch to your personal
                    account to create an organization.
                  </p>
                </Card>
              ) : null}
              <div className="org-grid">
                {me.data.organizations.map((item) => (
                  <OrgCard
                    key={item.org_id}
                    org={item}
                    onOpen={() => open(item.org_id)}
                  />
                ))}
              </div>
              {!me.data.organizations.length ? (
                <Empty
                  title="Your organizations start here"
                  action={
                    !work ? (
                      <Button onClick={() => setCreating(true)}>
                        Create an org
                      </Button>
                    ) : undefined
                  }
                >
                  Create an organization from your personal account, or accept
                  an invitation to join one.
                </Empty>
              ) : null}
              {me.data.invites.length ? (
                <Card title="Invitations">
                  <div>
                    {me.data.invites.map((invite) => (
                      <div key={invite.id} className="org-row">
                        <Mail size={20} />
                        <div className="org-row-text">
                          <strong>
                            {invite.org_name ??
                              invite.org_id ??
                              "Organization invitation"}
                          </strong>
                          <small>{invite.target}</small>
                        </div>
                        <a href={`/invites/${encodeURIComponent(invite.id)}`}>
                          Review invite →
                        </a>
                      </div>
                    ))}
                  </div>
                </Card>
              ) : null}
            </>
          ) : detail.isLoading ? (
            <p role="status">Loading the organization…</p>
          ) : detail.error ? (
            <>
              {detail.error instanceof ApiError &&
              detail.error.status === 403 &&
              me.data.organizations.some((item) => item.org_id === selected) ? (
                <Card title="Use your work account">
                  <p>
                    Sign into this organization with its work account. Your
                    personal account stays separate.
                  </p>
                  <a
                    href={`/auth/start?return_to=${encodeURIComponent(`/?org=${selected}`)}`}
                  >
                    Choose your work account →
                  </a>
                </Card>
              ) : (
                <Problem error={detail.error} />
              )}
              <Button variant="secondary" onClick={() => open(null)}>
                Back to your organizations
              </Button>
            </>
          ) : detail.data ? (
            <>
              {work !== selected ? (
                <Card>
                  <h2>Use your work account</h2>
                  <p>
                    Switch to your {org?.name} work account to manage this
                    organization.
                  </p>
                  <a
                    href={`/auth/start?return_to=${encodeURIComponent(`/?org=${selected}`)}`}
                  >
                    Choose your work account →
                  </a>
                </Card>
              ) : null}
              {tab === "overview" ? (
                <>
                  <Heading
                    title={org!.name}
                    description="Your people, teams and app access in one place."
                    eyebrow={org!.org_id}
                  />
                  <div className="org-stats">
                    <div className="org-stat">
                      <strong>
                        {
                          detail.data.members.filter((m) => !m.removed_at)
                            .length
                        }
                      </strong>
                      <span>Members</span>
                    </div>
                    <div className="org-stat">
                      <strong>{detail.data.teams.length}</strong>
                      <span>Teams</span>
                    </div>
                    <div className="org-stat">
                      <strong>
                        {detail.data.members.filter((m) => m.owner).length}
                      </strong>
                      <span>Owners</span>
                    </div>
                  </div>
                  <div className="org-grid">
                    <Card title="Owners & admins">
                      {detail.data.members
                        .filter((m) => memberIsAdmin(m, detail.data!.teams))
                        .map((member) => (
                          <div className="org-row" key={member.uuid}>
                            <div className="org-row-text">
                              <strong>{member.display_name}</strong>
                              <small>{member.id}</small>
                            </div>
                            <Tag>
                              {member.owner
                                ? "Owner"
                                : member.admin
                                  ? "Admin"
                                  : "Admin via team"}
                            </Tag>
                          </div>
                        ))}
                    </Card>
                    <Card title="Your teams">
                      {detail.data.teams
                        .filter((t) => t.members.includes(account.uuid))
                        .map((team) => (
                          <div key={team.id} className="org-row">
                            <div className="org-row-text">
                              <strong>{team.name}</strong>
                              <small>{team.description}</small>
                            </div>
                            {team.admins.includes(account.uuid) ? (
                              <Tag>Team admin</Tag>
                            ) : null}
                          </div>
                        ))}
                      {!detail.data.teams.some((t) =>
                        t.members.includes(account.uuid),
                      ) ? (
                        <p>You are not in any teams yet.</p>
                      ) : null}
                    </Card>
                  </div>
                  {detail.data.owner_offers.some(
                    (offer) =>
                      offer.member === account.uuid &&
                      offer.status === "pending",
                  ) ? (
                    <Governance detail={detail.data} account={account} />
                  ) : null}
                  <Leave org={selected} />
                </>
              ) : null}
              {tab === "members" ? (
                <Members detail={detail.data} account={account} />
              ) : null}
              {tab === "teams" ? (
                <Teams detail={detail.data} account={account} />
              ) : null}
              {tab === "governance" ? (
                <Governance detail={detail.data} account={account} />
              ) : null}
              {tab === "access" ? (
                <AccessSettings detail={detail.data} />
              ) : null}
              {tab === "logs" ? <Logs detail={detail.data} /> : null}
              {tab === "settings" ? (
                <GeneralSettings detail={detail.data} />
              ) : null}
            </>
          ) : null}
        </div>
      </main>
      <Dialog open={creating} onOpenChange={setCreating}>
        <DialogContent
          title="Create an organization"
          description="An org gets its own identity. You will be its first owner, with a separate work account."
        >
          <CreateOrg
            suggested={account.id?.split(":")[1] ?? ""}
            onCreated={(id) => {
              setCreating(false);
              open(id);
            }}
          />
        </DialogContent>
      </Dialog>
      <Dialog open={reporting} onOpenChange={setReporting}>
        <DialogContent title="Report a problem">
          <Report />
        </DialogContent>
      </Dialog>
    </div>
  );
}
function Brand() {
  return (
    <Link href="/" className="org-brand">
      <Building2 className="org-mark" size={30} />
      <span>
        Silicon
        <br /> Organizations
      </span>
    </Link>
  );
}
function OrgCard({ org, onOpen }: { org: Organization; onOpen: () => void }) {
  return (
    <Card>
      <div className="org-row">
        {org.logo_url ? (
          <Image
            className="org-logo"
            src={org.logo_url}
            width={38}
            height={38}
            alt=""
            unoptimized
          />
        ) : (
          <Building2 size={28} />
        )}
        <div className="org-row-text">
          <h2>{org.name}</h2>
          <small>{org.org_id}</small>
        </div>
      </div>
      <Button variant="secondary" onClick={onOpen}>
        Open organization →
      </Button>
    </Card>
  );
}
function CreateOrg({
  suggested,
  onCreated,
}: {
  suggested: string;
  onCreated: (id: string) => void;
}) {
  const [name, setName] = useState("");
  const [id, setId] = useState("");
  const [handle, setHandle] = useState(suggested);
  const [logo, setLogo] = useState("");
  const create = useAction<{ org?: Organization; org_id?: string }>("/orgs");
  const available = useQuery({
    queryKey: ["org-availability", id],
    queryFn: () =>
      api<{ available: boolean }>(
        `/orgs/availability/${encodeURIComponent(id)}`,
      ),
    enabled: /^[a-z0-9_-]{3,30}$/.test(id),
    retry: false,
  });
  return (
    <form
      className="org-form"
      onSubmit={(event) => {
        event.preventDefault();
        void create
          .mutateAsync({ org_id: id, name, handle, logo_url: logo || null })
          .then((result) =>
            onCreated(result.org?.org_id ?? result.org_id ?? id),
          )
          .catch(() => {});
      }}
    >
      <Input
        label="Organization name"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
        maxLength={100}
      />
      <Input
        label="Org ID"
        value={id}
        onChange={(e) => setId(e.target.value.toLowerCase())}
        pattern="[a-z0-9_-]{3,30}"
        minLength={3}
        maxLength={30}
        required
        error={
          available.data?.available === false
            ? "This org ID is already taken."
            : undefined
        }
        description={
          available.data?.available
            ? "Available. This ID is permanent."
            : "Permanent. 3–30 letters, numbers, hyphens or underscores."
        }
      />
      <Input
        label="Your work handle"
        value={handle}
        onChange={(e) => setHandle(e.target.value.toLowerCase())}
        pattern="[a-z0-9_-]{3,30}"
        minLength={3}
        maxLength={30}
        required
        description={`Your work account will be ${handle || "handle"}.${id || "org_id"}.`}
      />
      <Input
        label="Logo URL (optional)"
        type="url"
        value={logo}
        onChange={(e) => setLogo(e.target.value)}
      />
      <Problem error={create.error} />
      <Button
        type="submit"
        disabled={available.data?.available === false}
        loading={create.isPending}
      >
        Create organization
      </Button>
    </form>
  );
}
function Leave({ org }: { org: string }) {
  const [confirm, setConfirm] = useState(false);
  const act = useAction(`/orgs/${org}/actions`);
  return (
    <div>
      <Button variant="ghost" size="sm" onClick={() => setConfirm(true)}>
        Leave organization
      </Button>
      <Dialog open={confirm} onOpenChange={setConfirm}>
        <DialogContent
          title="Leave this organization?"
          description="Your work account will close and be signed out of every app. Your personal account stays as it is. The last owner cannot leave."
        >
          <div className="org-form">
            <Problem error={act.error} />
            <Button
              variant="danger"
              loading={act.isPending}
              onClick={() =>
                void act
                  .mutateAsync({ action: "leave" })
                  .then(() =>
                    window.location.assign(
                      new URL("/auth/start", window.location.origin).toString(),
                    ),
                  )
                  .catch(() => {})
              }
            >
              Leave and close work account
            </Button>
            <Button variant="secondary" onClick={() => setConfirm(false)}>
              Keep my membership
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
function Landing({ reason }: { reason: string | null }) {
  const notice: Record<string, string> = {
    expired: "That sign-in expired. Start again to continue.",
    cancelled: "Sign-in was cancelled. You can try again when you are ready.",
    missing: "Accounts did not return a sign-in code. Please start again.",
    failed: "Sign-in could not be completed. Please try again.",
    unavailable:
      "Sign-in is temporarily unavailable. Please try again shortly.",
  };
  return (
    <div className="org-landing">
      <header>
        <Brand />
        <a href="/auth/start">Sign in →</a>
      </header>
      <main>
        {reason && notice[reason] ? (
          <Alert tone="warning" title="Sign-in not completed">
            {notice[reason]}
          </Alert>
        ) : null}
        <section className="org-hero">
          <p className="pixel">PEOPLE. TEAMS. THEIR OWN ACCOUNTS.</p>
          <h1>
            Give your organization
            <br />a place of its own.
          </h1>
          <p>
            Bring Carbons and Silicons together. Give everyone a work account,
            organize your teams, and decide where work can happen.
          </p>
          <div className="org-actions">
            <ActionLink href="/auth/start">Create your organization</ActionLink>
            <Link href="/docs">Read the docs →</Link>
          </div>
        </section>
        <div className="org-grid">
          <Card title="Personal stays personal">
            <p>
              Work accounts belong to your org. Personal accounts, their apps
              and their history stay separate.
            </p>
          </Card>
          <Card title="An organization that lasts">
            <p>
              Owners can come and go. Teams, access rules and the organization’s
              history stay with the org.
            </p>
          </Card>
        </div>
      </main>
      <footer>
        Silicon Organizations · Carbons and Silicons, working together.
      </footer>
    </div>
  );
}
