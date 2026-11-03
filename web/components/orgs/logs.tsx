"use client";
import { useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { api } from "@/lib/api";
import type { OrgDetail, LogEntry } from "@/lib/types";
import {
  ActionLink,
  Button,
  Card,
  Heading,
  Input,
  Select,
  Problem,
  date,
} from "./parts";
export function Logs({ detail }: { detail: OrgDetail }) {
  const [member, setMember] = useState("all"),
    [team, setTeam] = useState("all"),
    [app, setApp] = useState(""),
    [kind, setKind] = useState(""),
    [from, setFrom] = useState(""),
    [to, setTo] = useState("");
  const params = new URLSearchParams();
  if (member !== "all") params.set("member", member);
  if (team !== "all") params.set("team", team);
  if (app) params.set("app", app);
  if (kind) params.set("kind", kind);
  if (from)
    params.set("from", String(Math.floor(new Date(from).getTime() / 1000)));
  if (to) params.set("to", String(Math.floor(new Date(to).getTime() / 1000)));
  const path = `/orgs/${detail.org.org_id}/logs?${params}`;
  const logs = useInfiniteQuery({
    queryKey: ["logs", detail.org.org_id, params.toString()],
    initialPageParam: 0,
    queryFn: ({ pageParam }) =>
      api<{ events: LogEntry[]; next_cursor: number; has_more: boolean }>(
        `${path}&after=${pageParam}&limit=200`,
      ),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
    retry: false,
  });
  const rows = logs.data?.pages.flatMap((page) => page.events) ?? [];
  const display = (id: string | undefined | null) =>
    detail.members.find((item) => item.uuid === id)?.id ?? id ?? "System";
  return (
    <>
      <Heading
        title="Activity log"
        description="The organization’s record of its work accounts. Personal activity and other organizations never appear here."
      >
        <ActionLink
          href={`/api/orgs${path}&format=csv`}
          download
          variant="secondary"
        >
          <Download size={16} />
          Export CSV
        </ActionLink>
      </Heading>
      <Card>
        <div className="org-filters">
          <Select
            label="Member"
            value={member}
            onValueChange={setMember}
            options={[
              { value: "all", label: "All visible members" },
              ...detail.members.map((item) => ({
                value: item.uuid,
                label: item.id ?? item.display_name,
              })),
            ]}
          />
          <Select
            label="Team"
            value={team}
            onValueChange={setTeam}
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
            value={app}
            onChange={(event) => setApp(event.target.value)}
            placeholder="Any app"
          />
          <Input
            label="Event kind"
            value={kind}
            onChange={(event) => setKind(event.target.value)}
            placeholder="Any event"
          />
          <Input
            label="From"
            type="datetime-local"
            value={from}
            onChange={(event) => setFrom(event.target.value)}
          />
          <Input
            label="To"
            type="datetime-local"
            value={to}
            onChange={(event) => setTo(event.target.value)}
          />
        </div>
      </Card>
      <Problem error={logs.error} />
      {logs.isLoading ? (
        <p role="status">Loading activity…</p>
      ) : (
        <Card>
          {rows.length ? (
            <div className="org-table-wrap">
              <table className="org-table">
                <thead>
                  <tr>
                    <th>When</th>
                    <th>Who</th>
                    <th>What happened</th>
                    <th>Member / app</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((entry, index) => (
                    <tr key={entry.id ?? index}>
                      <td>
                        <time>
                          {date(
                            entry.at ?? entry.occurred_at ?? entry.created_at,
                          )}
                        </time>
                      </td>
                      <td>{display(entry.actor)}</td>
                      <td>
                        {entry.kind.replace(/[._]/g, " ")}
                        <details>
                          <summary>Details</summary>
                          <pre>
                            {JSON.stringify(
                              entry.data ?? entry.details ?? {},
                              null,
                              2,
                            )}
                          </pre>
                        </details>
                      </td>
                      <td>
                        {entry.member ? display(entry.member) : "—"}
                        {entry.app ? (
                          <>
                            <br />
                            {entry.app}
                          </>
                        ) : null}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <p>No activity matches these filters.</p>
          )}
        </Card>
      )}
      {logs.hasNextPage ? (
        <Button
          variant="secondary"
          loading={logs.isFetchingNextPage}
          onClick={() => void logs.fetchNextPage()}
        >
          Load more activity
        </Button>
      ) : null}
    </>
  );
}
