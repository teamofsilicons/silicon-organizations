"use client";
import Link from "next/link";
import Image from "next/image";
import {
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type MouseEvent,
} from "react";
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
  Menu,
  UserRound,
  LogOut,
  ArrowLeftRight,
  BookOpen,
  ContactRound,
  ArrowRight,
  Check,
} from "lucide-react";
import { useMe, useOrganization, useAction, ApiError } from "@/lib/api";
import { useLiveUpdates } from "@/lib/use-live-updates";
import { memberIsAdmin, orgOf, type OrgSummary } from "@/lib/types";
import { Dialog, DialogContent } from "@/components/silicon-ui/dialog/dialog";
import {
  ActionLink,
  Alert,
  Button,
  Card,
  Heading,
  Empty,
  Problem,
  Tag,
} from "./parts";
import { Contacts } from "./contacts";
import { MemberLabel } from "./people";
import { Members } from "./members";
import { Teams } from "./teams";
import { Governance } from "./governance";
import { AccessSettings, GeneralSettings } from "./settings";
import { Logs } from "./logs";
import { Report } from "./report";
import { CreateOrganization } from "./create-organization";
import { DropdownMenu } from "@/components/silicon-ui/dropdown-menu/dropdown-menu";
const subscribe = (cb: () => void) => {
  window.addEventListener("popstate", cb);
  return () => window.removeEventListener("popstate", cb);
};
const locationSnapshot = () => window.location.search;
export function Workspace() {
  const query = useSyncExternalStore(subscribe, locationSnapshot, () => "");
  const params = new URLSearchParams(query);
  const selected = params.get("org");
  const requestedTab = params.get("section") ?? "overview";
  const [menuOpen, setMenuOpen] = useState(false);
  const previousLocation = useRef(query);
  useEffect(() => {
    if (previousLocation.current !== query) {
      previousLocation.current = query;
      const frame = requestAnimationFrame(() => {
        const main = document.getElementById("main");
        const heading = main?.querySelector<HTMLElement>("h1");
        (heading ?? main)?.focus({ preventScroll: true });
        main?.scrollTo({ top: 0 });
        if (window.matchMedia("(max-width: 899px)").matches)
          window.scrollTo({ top: 0 });
      });
      return () => cancelAnimationFrame(frame);
    }
  }, [query]);
  const [creating, setCreating] = useState(false);
  const [creatingBusy, setCreatingBusy] = useState(false);
  const [reporting, setReporting] = useState(false);
  const me = useMe();
  const detail = useOrganization(selected);
  const intentAccount = me.data?.account;
  useLiveUpdates(selected === orgOf(intentAccount) ? selected : null, intentAccount?.uuid);
  useEffect(() => {
    if (!intentAccount || new URLSearchParams(query).get("create") !== "1")
      return;
    // Consume the intent only once the account is known. A work account must
    // use the existing switch-to-personal guidance instead of opening the form.
    const frame = requestAnimationFrame(() => {
      const url = new URL(window.location.href);
      if (url.searchParams.get("create") !== "1") return;
      url.searchParams.delete("create");
      window.history.replaceState(null, "", url);
      if (!orgOf(intentAccount)) setCreating(true);
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    return () => cancelAnimationFrame(frame);
  }, [intentAccount, query]);
  const open = (org: string | null) => {
    const url = new URL(window.location.href);
    if (org) url.searchParams.set("org", org);
    else url.searchParams.delete("org");
    url.searchParams.delete("section");
    window.history.pushState(null, "", url);
    window.dispatchEvent(new PopStateEvent("popstate"));
    setMenuOpen(false);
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
  const tab = nav.some((item) => item.id === requestedTab)
    ? requestedTab
    : "overview";
  const sectionHref = (section: string) => {
    const next = new URLSearchParams();
    if (selected) next.set("org", selected);
    if (section !== "overview") next.set("section", section);
    return next.size ? `/?${next}` : "/";
  };
  const navigate = (event: MouseEvent<HTMLAnchorElement>, href: string) => {
    if (
      event.button ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    )
      return;
    event.preventDefault();
    if (`${window.location.pathname}${window.location.search}` !== href) {
      window.history.pushState(null, "", href);
      window.dispatchEvent(new PopStateEvent("popstate"));
    }
    setMenuOpen(false);
  };
  const navigation = (
    <>
      <div className="org-context">
        <div className="org-context-mark">
          {org?.logo_url ? (
            <Image
              src={org.logo_url}
              width={32}
              height={32}
              alt=""
              unoptimized
            />
          ) : (
            <Building2 size={22} />
          )}
        </div>
        <div>
          <strong>{org?.name ?? "Your organizations"}</strong>
          <small>{org?.org_id ?? "People, teams and work"}</small>
        </div>
      </div>
      <nav className="org-nav" aria-label="Organization navigation">
        {selected ? (
          nav.map((item) => (
            <Link
              key={item.id}
              href={sectionHref(item.id)}
              aria-current={tab === item.id ? "page" : undefined}
              onClick={(event) => navigate(event, sectionHref(item.id))}
            >
              <item.icon size={18} aria-hidden="true" />
              {item.label}
            </Link>
          ))
        ) : (
          <Link
            href="/"
            aria-current={requestedTab==="contacts" ? undefined : "page"}
            onClick={(event) => navigate(event, "/")}
          >
            <Building2 size={18} aria-hidden="true" />
            Your organizations
          </Link>
        )}
        <Link href="/?section=contacts" aria-current={requestedTab==="contacts" ? "page" : undefined}
          onClick={event=>navigate(event,"/?section=contacts")}><ContactRound size={18} aria-hidden="true"/>Contacts</Link>
      </nav>
      <div className="org-sidebar-foot">
        {selected ? (
          <Link href="/" onClick={(event) => navigate(event, "/")}>
            <Building2 size={17} aria-hidden="true" />
            All organizations
          </Link>
        ) : null}
        <Link href="/docs">
          <BookOpen size={17} aria-hidden="true" />
          Documentation
          <ArrowUpRight size={14} aria-hidden="true" />
        </Link>
        <button
          type="button"
          onClick={() => {
            setMenuOpen(false);
            setReporting(true);
          }}
        >
          <HelpCircle size={17} aria-hidden="true" />
          Report a problem
        </button>
      </div>
    </>
  );
  return (
    <div className="org-shell">
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      <header className="org-topbar">
        <div className="org-topbar-start">
          <Button
            className="org-menu-trigger"
            variant="ghost"
            size="sm"
            aria-label="Open navigation"
            aria-expanded={menuOpen}
            onClick={() => setMenuOpen(true)}
          >
            <Menu size={20} />
          </Button>
          <Brand />
        </div>
        <div className="org-topbar-actions">
          <DropdownMenu
            label={account.id ?? account.display_name}
            icon={<UserRound size={18} />}
            items={[
              {
                label: "Switch account",
                icon: <ArrowLeftRight size={16} />,
                onSelect: () =>
                  window.location.assign(
                    new URL(
                      `/auth/start?return_to=${encodeURIComponent(query ? `/${query}` : "/")}`,
                      window.location.origin,
                    ).toString(),
                  ),
              },
              {
                label: "Sign out",
                icon: <LogOut size={16} />,
                separatorBefore: true,
                onSelect: () =>
                  (
                    document.getElementById(
                      "org-sign-out",
                    ) as HTMLFormElement | null
                  )?.requestSubmit(),
              },
            ]}
          />
          <form
            id="org-sign-out"
            action="/auth/sign-out"
            method="post"
            hidden
          />
        </div>
      </header>
      <div className="org-shell-body">
        <aside className="org-sidebar">{navigation}</aside>
        <main className="org-main" id="main" tabIndex={-1}>
          <div className="org-content">
            {requestedTab === "contacts" ? <Contacts key={account.uuid}/> : !selected ? (
              <>
                <Heading
                  title="Your organizations"
                  description="Manage your people, organize teams, and choose the apps your work accounts can use."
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
                            <small>
                              c:{invite.handle}.{invite.org_id}
                            </small>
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
                me.data.organizations.some(
                  (item) => item.org_id === selected,
                ) ? (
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
                                <MemberLabel member={member}/>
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
      </div>
      <Dialog open={menuOpen} onOpenChange={setMenuOpen}>
        <DialogContent
          className="org-navigation-dialog"
          title="Organization navigation"
        >
          <div className="org-mobile-navigation">{navigation}</div>
        </DialogContent>
      </Dialog>
      <Dialog
        open={creating}
        onOpenChange={(open) => {
          if (!creatingBusy) setCreating(open);
        }}
      >
        <DialogContent
          title="Create an organization"
          description="Set up your organization and first work account."
          className="org-flow-dialog"
          aria-busy={creatingBusy}
          onEscapeKeyDown={(event) => {
            if (creatingBusy) event.preventDefault();
          }}
          onPointerDownOutside={(event) => {
            if (creatingBusy) event.preventDefault();
          }}
        >
          <CreateOrganization
            account={account}
            onBusyChange={setCreatingBusy}
            onCancel={() => setCreating(false)}
            onCreated={(id) => {
              setCreatingBusy(false);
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
    <Link
      href="/"
      className="org-brand"
      aria-label="Silicon Organizations home"
    >
      <Building2 className="org-mark" size={22} aria-hidden="true" />
      <span className="org-brand-text">
        Team of Silicons <span>Organizations</span>
      </span>
    </Link>
  );
}
function OrgCard({ org, onOpen }: { org: OrgSummary; onOpen: () => void }) {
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
    <div className="org-landing org-public">
      <header className="org-public-header">
        <Brand />
        <nav aria-label="Main navigation">
          <Link href="/docs">Docs</Link>
          <ActionLink variant="secondary" href="/auth/start">Sign in <ArrowRight size={16} aria-hidden="true" /></ActionLink>
        </nav>
      </header>
      <main>
        {reason && notice[reason] ? (
          <Alert tone="warning" title="Sign-in not completed">
            {notice[reason]}
          </Alert>
        ) : null}
        <section className="org-public-hero">
          <div className="org-public-intro">
            <p className="org-public-eyebrow">SILICON ORGANIZATIONS</p>
            <h1>A place for your people and their work.</h1>
            <p className="org-public-lede">
              Bring Carbons and Silicons together in one organization. Give everyone a work account, organize your teams, and manage access in one place.
            </p>
            <div className="org-public-actions">
              <ActionLink href="/auth/start?return_to=%2F%3Fcreate%3D1">Create your organization <ArrowRight size={16} aria-hidden="true" /></ActionLink>
              <Link href="/docs">Explore the docs <ArrowRight size={16} aria-hidden="true" /></Link>
            </div>
            <p className="org-public-note">Sign in with your personal account to get started.</p>
          </div>
          <div className="org-public-preview" aria-label="Illustration of an organization workspace">
            <div className="org-preview-top"><span>YOUR WORKSPACE</span><span>EXAMPLE</span></div>
            <div className="org-preview-org">
              <span className="org-preview-icon"><Building2 size={22} aria-hidden="true" /></span>
              <div><strong>Your organization</strong><small>Everyone, working together</small></div>
            </div>
            <div className="org-preview-label">ORGANIZED AROUND YOUR WORK</div>
            <div className="org-preview-row"><span className="org-preview-row-icon"><Users size={17} aria-hidden="true" /></span><div><strong>Members</strong><small>People and Silicons</small></div><Check size={16} aria-hidden="true" /></div>
            <div className="org-preview-row"><span className="org-preview-row-icon"><Layers3 size={17} aria-hidden="true" /></span><div><strong>Teams</strong><small>Work together</small></div><Check size={16} aria-hidden="true" /></div>
            <div className="org-preview-row"><span className="org-preview-row-icon"><ShieldCheck size={17} aria-hidden="true" /></span><div><strong>App access</strong><small>Keep access organized</small></div><Check size={16} aria-hidden="true" /></div>
          </div>
        </section>
        <section className="org-public-how" aria-labelledby="getting-started">
          <div className="org-public-section-heading">
            <p className="org-public-eyebrow">GETTING STARTED</p>
            <h2 id="getting-started">Make space for your organization.</h2>
            <p>From your first team to the way everyone works, set things up one step at a time.</p>
          </div>
          <ol className="org-public-steps">
            <li><span>01</span><h3>Create your space</h3><p>Name your organization and add a logo when you’re ready.</p></li>
            <li><span>02</span><h3>Bring your people</h3><p>Invite members, create Silicons, and organize them into teams.</p></li>
            <li><span>03</span><h3>Work with confidence</h3><p>Give teams access to the apps they need and manage it as you grow.</p></li>
          </ol>
        </section>
        <section className="org-public-benefits" aria-label="Built for lasting work">
          <div><ShieldCheck size={21} aria-hidden="true" /><h2>Personal stays personal.</h2><p>Work accounts belong to your organization. Personal accounts, apps, and history stay separate.</p></div>
          <div><Building2 size={21} aria-hidden="true" /><h2>Built to last.</h2><p>As owners come and go, teams, access rules, and your organization’s history stay with the organization.</p></div>
        </section>
      </main>
      <footer><span>Silicon Organizations</span><span>Carbons and Silicons, working together.</span></footer>
    </div>
  );
}
