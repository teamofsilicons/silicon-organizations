"use client";
import { useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import {
  ChevronRight,
  Download,
  ScrollText,
  SlidersHorizontal,
} from "lucide-react";
import { EmptyState } from "@teamofsilicons/silicon-ui/empty-state";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { byDay, eventName } from "@/lib/activity";
import { api } from "@/lib/api";
import { backendUrl } from "@/lib/backend";
import type { LogEntry, OrgDetail } from "@/lib/types";
import {
  AccountAvatar,
  Button,
  ButtonLink,
  Input,
  Lead,
  Loading,
  Page,
  Problem,
  Section,
  Select,
  styles,
  Tile,
} from "./parts";
import { MemberPicker, useKnown } from "./people";

const none = { member: "", team: "all", app: "", kind: "", from: "", to: "" };
const seconds = (value: string) =>
  String(Math.floor(new Date(value).getTime() / 1000));

export function Logs({ detail }: { detail: OrgDetail }) {
  const org = detail.org.org_id;
  const [filters, setFilters] = useState(none);
  const [filtering, setFiltering] = useState(false);
  const set = (change: Partial<typeof none>) =>
    setFilters({ ...filters, ...change });
  const params = new URLSearchParams();
  if (filters.member) params.set("member", filters.member);
  if (filters.team !== "all") params.set("team", filters.team);
  if (filters.app) params.set("app", filters.app.trim());
  if (filters.kind)
    params.set("kind", filters.kind.trim().toLowerCase().replaceAll(" ", "."));
  if (filters.from) params.set("from", seconds(filters.from));
  if (filters.to) params.set("to", seconds(filters.to));
  const active = params.size;
  const path = `/orgs/${org}/logs?${params}`;
  const logs = useInfiniteQuery({
    queryKey: ["logs", org, params.toString()],
    initialPageParam: 0,
    queryFn: ({ pageParam, signal }) =>
      api<{ events: LogEntry[]; next_cursor: number; has_more: boolean }>(
        `${path}&order=desc&limit=50${pageParam ? `&before=${pageParam}` : ""}`,
        { signal },
      ),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
    placeholderData: (previous) => previous,
    retry: false,
  });
  const events = logs.data?.pages.flatMap((page) => page.events) ?? [];
  return (
    <>
      <PageBar
        title="Activity log"
        actions={
          <>
            <Button
              size="sm"
              variant="secondary"
              aria-expanded={filtering}
              onClick={() => setFiltering(!filtering)}
            >
              <SlidersHorizontal size={16} aria-hidden="true" />
              {active ? `Filters (${active})` : "Filters"}
            </Button>
            <ButtonLink
              size="sm"
              variant="secondary"
              href={backendUrl(`/v1${path}&format=csv`)}
              download
              aria-label="Export CSV"
            >
              <Download size={16} aria-hidden="true" />
              <span className={styles.wideOnly}>Export CSV</span>
            </ButtonLink>
          </>
        }
      />
      <Page>
        <Lead>
          What happened with this organization’s work accounts, newest first.
          Personal activity and other organizations never appear here.
        </Lead>
        {filtering ? (
          <Section
            title="Filters"
            action={
              active ? (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => setFilters(none)}
                >
                  Clear filters
                </Button>
              ) : undefined
            }
            box
          >
            <div className={styles.filters}>
              <MemberPicker
                label="Member"
                org={org}
                members={detail.members}
                value={filters.member}
                placeholder="All visible members"
                onChange={(member) => set({ member })}
              />
              <Select
                label="Team"
                value={filters.team}
                onValueChange={(team) => set({ team })}
                options={[
                  { value: "all", label: "All visible teams" },
                  ...detail.teams.map((item) => ({
                    value: item.id,
                    label: item.name,
                  })),
                ]}
              />
              <Input
                label="App ID"
                value={filters.app}
                onChange={(event) => set({ app: event.target.value })}
                placeholder="Any app"
              />
              <Input
                label="Event"
                value={filters.kind}
                onChange={(event) => set({ kind: event.target.value })}
                placeholder="Any event, such as member.joined"
              />
              <Input
                label="From"
                type="datetime-local"
                value={filters.from}
                onChange={(event) => set({ from: event.target.value })}
              />
              <Input
                label="To"
                type="datetime-local"
                value={filters.to}
                onChange={(event) => set({ to: event.target.value })}
              />
            </div>
          </Section>
        ) : null}
        <Problem error={logs.error} />
        {logs.isLoading ? (
          <Loading label="Loading activity" />
        ) : events.length ? (
          <div className={styles.feed} aria-busy={logs.isPlaceholderData}>
            {byDay(events).map((day) => (
              <Section key={day.key} title={day.label}>
                {day.events.map((entry) => (
                  <Event key={entry.id} entry={entry} detail={detail} />
                ))}
              </Section>
            ))}
          </div>
        ) : logs.isSuccess ? (
          <EmptyState
            className={styles.empty}
            icon={<ScrollText size={22} aria-hidden="true" />}
            title={active ? "Nothing matches these filters" : "No activity yet"}
            description={
              active
                ? "Change or clear the filters to see more."
                : "Invitations, role changes and app access changes will show here."
            }
          />
        ) : null}
        {logs.hasNextPage ? (
          <div className={styles.more}>
            <Button
              variant="secondary"
              loading={logs.isFetchingNextPage}
              onClick={() => void logs.fetchNextPage()}
            >
              Load more activity
            </Button>
          </div>
        ) : null}
      </Page>
    </>
  );
}
function Event({ entry, detail }: { entry: LogEntry; detail: OrgDetail }) {
  const known = useKnown();
  const find = (id: unknown) =>
    detail.members.find((member) => member.uuid === id);
  const name = (id: string) => {
    const member = find(id);
    return member ? known(member).display_name : id;
  };
  const actor = find(entry.actor);
  const at = new Date(entry.occurred_at * 1000);
  const about = [
    entry.member && entry.member !== entry.actor ? name(entry.member) : null,
    detail.teams.find((team) => team.id === entry.team)?.name,
    entry.app,
  ].filter(Boolean);
  const facts: [string, string][] = [
    ["When", at.toLocaleString()],
    ["Event", entry.kind],
    ["By", actor?.id ?? entry.actor ?? "System"],
    ...(entry.member
      ? [["Member", find(entry.member)?.id ?? entry.member] as [string, string]]
      : []),
    ...Object.entries(entry.data ?? {}).map(
      ([key, value]): [string, string] => [
        key.replaceAll("_", " "),
        typeof value === "string"
          ? (find(value)?.id ?? value)
          : JSON.stringify(value, null, 2),
      ],
    ),
  ];
  return (
    <li>
      <details className={styles.event}>
        <summary className={styles.link}>
          {actor ? (
            <AccountAvatar person={known(actor)} />
          ) : (
            <Tile>
              <ScrollText size={16} />
            </Tile>
          )}
          <span className={styles.text}>
            <span className={styles.rowTitle}>{eventName(entry.kind)}</span>
            <span className={styles.rowDetail}>
              {[actor ? name(entry.actor) : "System", ...about].join(" · ")}
            </span>
          </span>
          <time className={styles.time} dateTime={at.toISOString()}>
            {at.toLocaleTimeString(undefined, { timeStyle: "short" })}
          </time>
          <ChevronRight
            className={styles.chevron}
            size={16}
            aria-hidden="true"
          />
        </summary>
        <dl className={styles.facts}>
          {facts.map(([label, value]) => (
            <div key={label} style={{ display: "contents" }}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </details>
    </li>
  );
}
