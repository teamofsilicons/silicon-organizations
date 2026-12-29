"use client";
import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "next/navigation";
import {
  ArrowLeftRight,
  BookOpen,
  Building2,
  ContactRound,
  HelpCircle,
  KeyRound,
  Layers3,
  LogOut,
  Plus,
  ScrollText,
  Settings2,
  ShieldCheck,
  Users,
} from "lucide-react";
import {
  AccountMenu,
  AccountMenuAvatar,
  AccountMenuItem,
  AccountMenuSeparator,
} from "@teamofsilicons/silicon-ui/account-menu";
import { AppShell } from "@teamofsilicons/silicon-ui/app-shell";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import {
  NavItem,
  NavList,
  NavSection,
} from "@teamofsilicons/silicon-ui/nav-list";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { useToastStack } from "@teamofsilicons/silicon-ui/toast-stack";
import { Mark } from "@/components/mark";
import { api, ApiError, message, useMe, useOrganization } from "@/lib/api";
import {
  contactsHref,
  followLink,
  go,
  homeHref,
  orgHref,
  type Section as SectionId,
} from "@/lib/navigation";
import { orgOf, type Me, type OrgDetail } from "@/lib/types";
import { useLiveUpdates } from "@/lib/use-live-updates";
import { Contacts } from "./contacts";
import { CreateOrganization } from "./create-organization";
import { Governance } from "./governance";
import { Home } from "./home";
import { Logs } from "./logs";
import { Members } from "./members";
import { Overview } from "./overview";
import {
  Button,
  ButtonLink,
  Loading,
  OrgMark,
  Page,
  Problem,
  Row,
  Section,
  styles,
  Tile,
} from "./parts";
import { Report } from "./report";
import { AccessSettings, GeneralSettings } from "./settings";
import { Teams } from "./teams";

const signIn = (returnTo: string) =>
  `/auth/start?return_to=${encodeURIComponent(returnTo)}`;
const docsHref = "/docs";

/** What this account may open in the organization. The API checks every action again. */
function sectionsFor(caps: OrgDetail["capabilities"] | undefined) {
  const admin = !!caps && (caps.admin || caps.owner);
  return [
    { id: "overview", label: "Overview", icon: Building2, show: true },
    { id: "members", label: "Members", icon: Users, show: true },
    { id: "teams", label: "Teams", icon: Layers3, show: true },
    {
      id: "governance",
      label: "Owners & votes",
      icon: ShieldCheck,
      show: !!caps?.owner,
    },
    { id: "access", label: "App access", icon: KeyRound, show: admin },
    {
      id: "logs",
      label: "Activity log",
      icon: ScrollText,
      show: admin || !!caps?.team_admins.length,
    },
    { id: "settings", label: "Settings", icon: Settings2, show: admin },
  ].filter((item) => item.show) as {
    id: SectionId;
    label: string;
    icon: typeof Building2;
  }[];
}

export function Workspace({ briefcase }: { briefcase: string }) {
  const params = useSearchParams();
  const me = useMe();
  // Asked for together with the account, not after it.
  useOrganization(params.get("org"));
  if (me.data) return <SignedIn me={me.data} briefcase={briefcase} />;
  if (me.error instanceof ApiError && me.error.status === 401)
    return (
      <main className={styles.center}>
        <div className={styles.notice} data-sq="surface">
          <h1>You&apos;re signed out</h1>
          <p>
            Your session in this browser ended. Log in again to return to your
            organizations.
          </p>
          <div className={styles.formActions}>
            <ButtonLink href={signIn(params.size ? `/?${params}` : "/")}>
              Log in
            </ButtonLink>
          </div>
        </div>
      </main>
    );
  return (
    <main className={styles.center}>
      {me.error ? (
        <div className={styles.notice} data-sq="surface">
          <Problem error={me.error} />
          <div className={styles.formActions}>
            <Button onClick={() => void me.refetch()}>Try again</Button>
          </div>
        </div>
      ) : (
        <p role="status">Opening your organizations…</p>
      )}
    </main>
  );
}

function SignedIn({ me, briefcase }: { me: Me; briefcase: string }) {
  const params = useSearchParams();
  const query = params.toString();
  const selected = params.get("org");
  const requested = params.get("section") ?? "overview";
  const { account } = me;
  const work = orgOf(account);
  const { toast } = useToastStack();
  const detail = useOrganization(selected);
  useLiveUpdates(selected === work ? selected : null, account.uuid);

  // The landing page's Create link comes back with ?create=1. A work account cannot create one: Home says how to switch.
  const [creating, setCreating] = useState(
    () => params.get("create") === "1" && !work,
  );
  const [creatingBusy, setCreatingBusy] = useState(false);
  const [reporting, setReporting] = useState(false);

  // A new page starts at its top, with keyboard focus on it.
  const previous = useRef(query);
  useEffect(() => {
    if (previous.current === query) return;
    previous.current = query;
    const main = document.getElementById("main");
    main?.focus({ preventScroll: true });
    main?.scrollTo({ top: 0 });
    window.scrollTo({ top: 0 });
  }, [query]);

  useEffect(() => {
    if (params.get("create") !== "1") return;
    const next = new URLSearchParams(params);
    next.delete("create");
    window.history.replaceState(
      null,
      "",
      `/${next.size ? `?${next}` : ""}${window.location.hash}`,
    );
  }, [params]);

  const sections = sectionsFor(detail.data?.capabilities);
  const section =
    sections.find((item) => item.id === requested)?.id ?? "overview";
  const onContacts = requested === "contacts";
  const title = onContacts
    ? "Contacts"
    : selected
      ? `${sections.find((item) => item.id === section)!.label} · ${detail.data?.org.name ?? selected}`
      : "Your organizations";
  useEffect(() => {
    document.title = `${title} · Silicon Organizations`;
  }, [title]);

  const switchAccount = () =>
    window.location.assign(
      new URL(signIn(query ? `/?${query}` : "/"), window.location.origin),
    );
  const signOut = () =>
    void api("/session/sign-out", { method: "POST" }).then(
      () => window.location.assign(new URL("/", window.location.origin)),
      (error) => toast({ type: "error", title: message(error) }),
    );
  const orgName = detail.data?.org.name ?? selected;

  const commands = [
    {
      id: "home",
      label: "Your organizations",
      group: "Go to",
      icon: <Building2 size={16} />,
      run: () => go("/"),
    },
    {
      id: "contacts",
      label: "Contacts",
      group: "Go to",
      icon: <ContactRound size={16} />,
      run: () => go(contactsHref),
    },
    ...(selected
      ? sections.map((item) => ({
          id: `section.${item.id}`,
          label: item.label,
          group: orgName ?? "Organization",
          icon: <item.icon size={16} />,
          run: () => go(orgHref(selected, item.id)),
        }))
      : []),
    ...me.organizations
      .filter((org) => org.org_id !== selected)
      .map((org) => ({
        id: `org.${org.org_id}`,
        label: org.name,
        description: org.org_id,
        group: "Organizations",
        icon: <OrgMark org={org} size={16} />,
        run: () => go(orgHref(org.org_id)),
      })),
    ...(!work
      ? [
          {
            id: "create",
            label: "Create an organization",
            group: "Actions",
            icon: <Plus size={16} />,
            run: () => setCreating(true),
          },
        ]
      : []),
    {
      id: "switch",
      label: "Switch account",
      group: "Actions",
      icon: <ArrowLeftRight size={16} />,
      run: switchAccount,
    },
    {
      id: "docs",
      label: "Read the docs",
      group: "Actions",
      icon: <BookOpen size={16} />,
      run: () =>
        window.location.assign(new URL(docsHref, window.location.origin)),
    },
    {
      id: "report",
      label: "Report a problem",
      group: "Actions",
      icon: <HelpCircle size={16} />,
      run: () => setReporting(true),
    },
    {
      id: "sign-out",
      label: "Sign out",
      group: "Actions",
      icon: <LogOut size={16} />,
      run: signOut,
    },
  ];

  return (
    <div onClick={followLink}>
      <AppShell
        brand={
          <a
            href={homeHref}
            className={styles.brand}
            data-sq="surface"
            aria-label="Silicon Organizations, home"
          >
            <Mark />
            <span>
              Silicon <b>Organizations</b>
            </span>
          </a>
        }
        nav={
          <NavList label="Organization navigation" className={styles.nav}>
            <NavItem
              href="/"
              icon={<Building2 aria-hidden="true" />}
              active={!selected && !onContacts}
            >
              Your organizations
            </NavItem>
            <NavItem
              href={contactsHref}
              icon={<ContactRound aria-hidden="true" />}
              active={onContacts}
            >
              Contacts
            </NavItem>
            {selected ? (
              <NavSection label={orgName ?? "Organization"}>
                {sections.map((item) => (
                  <NavItem
                    key={item.id}
                    href={orgHref(selected, item.id)}
                    icon={<item.icon aria-hidden="true" />}
                    active={!onContacts && section === item.id}
                  >
                    {item.label}
                  </NavItem>
                ))}
              </NavSection>
            ) : null}
          </NavList>
        }
        account={(place) => (
          <AccountMenu
            name={account.display_name}
            avatarSrc={account.pfp_url ?? undefined}
            showIdentity={false}
            presentation={place === "menu" ? "list" : "menu"}
            label={`Account, signed in as ${account.id ?? account.display_name}`}
          >
            <AccountMenuItem
              current
              icon={
                <AccountMenuAvatar
                  name={account.display_name}
                  src={account.pfp_url ?? undefined}
                />
              }
              description={account.id}
            >
              {account.display_name}
            </AccountMenuItem>
            <AccountMenuSeparator />
            <AccountMenuItem
              icon={<ArrowLeftRight size={16} aria-hidden="true" />}
              onClick={switchAccount}
            >
              Switch account
            </AccountMenuItem>
            <AccountMenuItem
              icon={<LogOut size={16} aria-hidden="true" />}
              onClick={signOut}
            >
              Sign out
            </AccountMenuItem>
          </AccountMenu>
        )}
        links={
          <>
            <ButtonLink href={docsHref} variant="soft" size="xs">
              Docs
            </ButtonLink>
            <Button variant="soft" size="xs" onClick={() => setReporting(true)}>
              Report a problem
            </Button>
          </>
        }
        linksLabel="Help"
        commands={commands}
        onCommand={(item) =>
          commands.find((command) => command.id === item.id)?.run()
        }
        onNavigate={({ event }) => followLink(event)}
        storageKey="so.sidebar-step"
      >
        {onContacts ? (
          <Contacts key={account.uuid} briefcase={briefcase} />
        ) : !selected ? (
          <Home me={me} onCreate={() => setCreating(true)} />
        ) : detail.data ? (
          <Organization
            key={selected}
            detail={detail.data}
            me={me}
            section={section}
            member={params.get("member")}
            team={params.get("team")}
          />
        ) : (
          <>
            <PageBar
              title={
                me.organizations.find((org) => org.org_id === selected)?.name ??
                selected
              }
            />
            <Page>
              {detail.error ? (
                <NoOrganization
                  org={selected}
                  error={detail.error}
                  member={me.organizations.some(
                    (org) => org.org_id === selected,
                  )}
                />
              ) : (
                <Loading label="Loading the organization" />
              )}
            </Page>
          </>
        )}
      </AppShell>
      <Dialog
        open={creating}
        onOpenChange={(open) => {
          if (!creatingBusy) setCreating(open);
        }}
      >
        <DialogContent
          title="Create an organization"
          description="Set up your organization and first work account."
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
              go(orgHref(id));
            }}
          />
        </DialogContent>
      </Dialog>
      <Dialog open={reporting} onOpenChange={setReporting}>
        <DialogContent
          title="Report a problem"
          description="Your report goes to the team that builds Silicon Organizations."
        >
          <Report />
        </DialogContent>
      </Dialog>
    </div>
  );
}

function Organization({
  detail,
  me,
  section,
  member,
  team,
}: {
  detail: OrgDetail;
  me: Me;
  section: SectionId;
  member: string | null;
  team: string | null;
}) {
  const { account } = me;
  if (section === "members")
    return <Members detail={detail} account={account} open={member} />;
  if (section === "teams")
    return <Teams detail={detail} account={account} open={team} />;
  if (section === "governance")
    return <Governance detail={detail} account={account} />;
  if (section === "access") return <AccessSettings detail={detail} />;
  if (section === "logs") return <Logs detail={detail} />;
  if (section === "settings") return <GeneralSettings detail={detail} />;
  return <Overview detail={detail} account={account} />;
}

function NoOrganization({
  org,
  error,
  member,
}: {
  org: string;
  error: Error;
  member: boolean;
}) {
  if (error instanceof ApiError && error.status === 403 && member)
    return (
      <Section
        title="Use your work account"
        description="This organization opens with its work account. Your personal account stays separate."
      >
        <Row
          lead={
            <Tile>
              <ArrowLeftRight size={16} />
            </Tile>
          }
          title={`Your work account at ${org}`}
        >
          <ButtonLink size="sm" href={signIn(orgHref(org))}>
            Choose your work account
          </ButtonLink>
        </Row>
      </Section>
    );
  return (
    <div className={styles.section}>
      <Problem error={error} />
      <div className={styles.formActions}>
        <ButtonLink variant="secondary" href="/">
          Back to your organizations
        </ButtonLink>
      </div>
    </div>
  );
}
