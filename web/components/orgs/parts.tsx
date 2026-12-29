"use client";
import {
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronRight, X } from "lucide-react";
import { Alert } from "@teamofsilicons/silicon-ui/alert";
import { Avatar } from "@teamofsilicons/silicon-ui/avatar";
import { Badge } from "@teamofsilicons/silicon-ui/badge";
import { Button } from "@teamofsilicons/silicon-ui/button";
import { ButtonLink } from "@teamofsilicons/silicon-ui/button-link";
import { Checkbox } from "@teamofsilicons/silicon-ui/checkbox";
import { Input } from "@teamofsilicons/silicon-ui/input";
import { Select } from "@teamofsilicons/silicon-ui/select";
import { SiliconImage } from "@teamofsilicons/silicon-ui/provider";
import { Skeleton } from "@teamofsilicons/silicon-ui/skeleton";
import { api, message } from "@/lib/api";
import { backendUrl } from "@/lib/backend";
import type { Account, OrgSummary, Settings, Team } from "@/lib/types";
import styles from "./orgs.module.css";
export { Alert, Badge, Button, ButtonLink, Checkbox, Input, Select, styles };

export function Problem({ error }: { error: unknown }) {
  return error ? (
    <Alert tone="danger" title="This could not be completed">
      {message(error)}
    </Alert>
  ) : null;
}
/** The column under a page's bar. */
export const Page = ({ children }: { children: ReactNode }) => (
  <div className={styles.page}>{children}</div>
);
export const Lead = ({ children }: { children: ReactNode }) => (
  <p className={styles.lead}>{children}</p>
);
export const Loading = ({ label }: { label: string }) => (
  <div className={styles.section}>
    <Skeleton label={label} avatar lines={4} />
  </div>
);
/** A titled part of a page: rows in one bordered list, or a box when `box` holds a form. */
export function Section({
  title,
  count,
  description,
  action,
  tone,
  box,
  children,
}: {
  title: string;
  count?: number;
  description?: ReactNode;
  action?: ReactNode;
  tone?: "danger";
  box?: boolean;
  children: ReactNode;
}) {
  return (
    <section className={styles.section} aria-label={title}>
      <div className={styles.sectionHead}>
        <div className={styles.sectionTitle}>
          <h2>{title}</h2>
          {count ? (
            <span className={styles.count}>
              <Badge size="sm">{count}</Badge>
            </span>
          ) : null}
          {action}
        </div>
        {description ? (
          <p className={styles.description}>{description}</p>
        ) : null}
      </div>
      {box ? (
        <div data-sq="surface" className={styles.box}>
          {children}
        </div>
      ) : (
        <ul data-sq="surface" className={styles.rows} data-tone={tone}>
          {children}
        </ul>
      )}
    </section>
  );
}
/** One row. With `href` the whole row is a link; `wide` puts its buttons under the words on a phone. */
export function Row({
  lead,
  title,
  detail,
  href,
  wide,
  children,
}: {
  lead?: ReactNode;
  title: ReactNode;
  detail?: ReactNode;
  href?: string;
  wide?: boolean;
  children?: ReactNode;
}) {
  const content = (
    <>
      {lead}
      <span className={styles.text}>
        <span className={styles.rowTitle}>{title}</span>
        {detail ? <span className={styles.rowDetail}>{detail}</span> : null}
      </span>
      {children ? <span className={styles.actions}>{children}</span> : null}
    </>
  );
  return href ? (
    <li>
      <a href={href} className={styles.link}>
        {content}
        <ChevronRight className={styles.chevron} size={16} aria-hidden="true" />
      </a>
    </li>
  ) : (
    <li className={styles.row} data-wide={wide || undefined}>
      {content}
    </li>
  );
}
export const Tile = ({ children }: { children: ReactNode }) => (
  <span data-sq="surface" className={styles.tile} aria-hidden="true">
    {children}
  </span>
);

type Pictured = Pick<Account, "display_name" | "id" | "pfp_url"> & {
  account_pfp_url?: string | null;
};
/** An account's photo or initials: round for a Carbon, square for a Silicon. */
export function AccountAvatar({
  person,
  size = "sm",
}: {
  person: Pictured;
  size?: "sm" | "md" | "xl";
}) {
  const photo = person.pfp_url ?? person.account_pfp_url ?? undefined;
  return (
    <Avatar
      aria-hidden="true"
      size={size}
      name={person.display_name || person.id || "Account"}
      src={
        photo?.startsWith("/v1/contacts/photos/")
          ? backendUrl(photo)
          : photo
      }
      className={person.id?.startsWith("si:") ? styles.silicon : undefined}
    />
  );
}
/** The two colours an organization without a logo is drawn in, always the same for the same id. */
export function markColours(id: string): CSSProperties {
  let sum = 0;
  for (const character of id) sum = (sum * 31 + character.charCodeAt(0)) % 997;
  const pair = (sum % 4) + 1;
  return {
    "--mark-from": `var(--silicon-mark-${pair}-from)`,
    "--mark-to": `var(--silicon-mark-${pair}-to)`,
  } as CSSProperties;
}
export function OrgMark({
  org,
  size = 28,
}: {
  org: Pick<OrgSummary, "org_id" | "name" | "logo_url">;
  size?: number;
}) {
  return (
    <span
      data-sq="surface"
      data-logo={org.logo_url ? "" : undefined}
      className={styles.mark}
      style={
        {
          ...markColours(org.org_id),
          "--mark-size": `${size}px`,
        } as CSSProperties
      }
      aria-hidden="true"
    >
      {org.logo_url ? (
        <SiliconImage src={org.logo_url} alt="" width={size} height={size} />
      ) : (
        (org.name.trim()[0] ?? org.org_id[0])?.toUpperCase()
      )}
    </span>
  );
}

export function date(value: number | string | undefined) {
  if (!value) return "—";
  const d = new Date(
    typeof value === "number" && value < 100000000000 ? value * 1000 : value,
  );
  return Number.isNaN(d.getTime())
    ? "—"
    : d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

const never = () => () => {};
/** A date in the reader's own time zone, which the server cannot know: it fills in when the page starts. */
export function When({ value }: { value: number | string | undefined }) {
  return (
    <>
      {useSyncExternalStore(
        never,
        () => date(value),
        () => "…",
      )}
    </>
  );
}

/** “Expires …”, or “Expired …” once that time has passed. */
export function Expiry({ value }: { value: number }) {
  return (
    <>
      {useSyncExternalStore(
        never,
        () =>
          `${value * 1000 > Date.now() ? "Expires" : "Expired"} ${date(value)}`,
        () => "…",
      )}
    </>
  );
}

export function TeamPicker({
  teams,
  value,
  onChange,
  label = "Teams",
}: {
  teams: Team[];
  value: string[];
  onChange: (value: string[]) => void;
  label?: string;
}) {
  return (
    <fieldset className={styles.fieldset}>
      <legend>{label}</legend>
      {teams.length ? (
        teams.map((team) => (
          <Checkbox
            key={team.id}
            label={team.name}
            description={
              team.admin_team
                ? "Admin team · membership grants org admin"
                : undefined
            }
            checked={value.includes(team.id)}
            onCheckedChange={(on) =>
              onChange(
                on ? [...value, team.id] : value.filter((id) => id !== team.id),
              )
            }
          />
        ))
      ) : (
        <p className={styles.help}>No teams yet.</p>
      )}
    </fieldset>
  );
}
type AppItem = { app_id: string; name: string };
export function AppsPicker({
  label,
  value,
  onChange,
  disabled,
}: {
  label: string;
  value: string[];
  onChange: (value: string[]) => void;
  disabled?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [notice, setNotice] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const search = query.trim();
  const results = useQuery({
    queryKey: ["apps", search],
    queryFn: () =>
      api<{ items?: AppItem[]; apps?: AppItem[] } | AppItem[]>(
        `/apps?q=${encodeURIComponent(search)}`,
      ),
    enabled: !disabled && search.length > 0,
    staleTime: 30000,
  });
  const apps = Array.isArray(results.data)
    ? results.data
    : (results.data?.items ?? results.data?.apps ?? []);
  const available = apps
    .filter((app) => !value.includes(app.app_id))
    .slice(0, 8);
  const exactId = /^[a-z0-9_-]+$/.test(search) ? search : null;
  const alreadySelected = exactId !== null && value.includes(exactId);
  const add = (id: string) => {
    if (disabled || !id || value.includes(id)) return;
    onChange([...value, id]);
    setNotice(`Added ${id} to your selection.`);
    setQuery("");
    input.current?.focus();
  };
  return (
    <div className={styles.fieldset}>
      <Input
        ref={input}
        label={label}
        disabled={disabled}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setNotice("");
        }}
        placeholder="Search app names or IDs"
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            if (exactId && !alreadySelected) add(exactId);
          }
        }}
        description="Choose an app from the results, or type an exact app ID and press Enter."
      />
      {value.length ? (
        <div className={styles.tags}>
          {value.map((id) => (
            <Button
              key={id}
              type="button"
              variant="soft"
              size="sm"
              disabled={disabled}
              aria-label={`Remove ${id}`}
              onClick={() => {
                onChange(value.filter((item) => item !== id));
                setNotice(`Removed ${id} from your selection.`);
                input.current?.focus();
              }}
            >
              {id}
              <X size={14} aria-hidden="true" />
            </Button>
          ))}
        </div>
      ) : null}
      {notice ? (
        <p className={styles.help} role="status">
          {notice}
        </p>
      ) : null}
      {search ? (
        <div className={styles.results}>
          {available.map((app) => (
            <Button
              key={app.app_id}
              type="button"
              variant="ghost"
              size="sm"
              disabled={disabled}
              onClick={() => add(app.app_id)}
            >
              {app.name} <small>{app.app_id}</small>
            </Button>
          ))}
          {results.isLoading ? (
            <p className={styles.help} role="status">
              Searching apps…
            </p>
          ) : null}
          {!results.isFetching && results.isSuccess && !available.length ? (
            <p className={styles.help} role="status">
              {apps.length || alreadySelected
                ? "Matching apps are already selected."
                : `No catalog apps found for “${search}”. Try another name or add an exact app ID.`}
            </p>
          ) : null}
          {exactId &&
          !alreadySelected &&
          !available.some((app) => app.app_id === exactId) ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={disabled}
              onClick={() => add(exactId)}
            >
              {`Add exact ID: ${exactId}`}
            </Button>
          ) : null}
          <Problem error={results.error} />
        </div>
      ) : null}
    </div>
  );
}
export function PolicyFields({
  value,
  onChange,
  scope = "org",
  restrictOnly = false,
}: {
  value: Settings;
  onChange: (value: Settings) => void;
  scope?: "org" | "team" | "member";
  restrictOnly?: boolean;
}) {
  return (
    <>
      {scope === "org" ? (
        <>
          <Select
            label="App access"
            value={value.mode}
            options={[
              { value: "everywhere", label: "Everywhere" },
              { value: "only", label: "Only these apps" },
              { value: "except", label: "Everywhere except these apps" },
            ]}
            onValueChange={(mode) =>
              onChange({ ...value, mode: mode as Settings["mode"] })
            }
          />
          {value.mode !== "everywhere" ? (
            <AppsPicker
              label={value.mode === "only" ? "Allowed apps" : "Excluded apps"}
              value={value.apps}
              onChange={(apps) => onChange({ ...value, apps })}
            />
          ) : null}
        </>
      ) : !restrictOnly ? (
        <AppsPicker
          label="Extra apps"
          value={value.extra_apps}
          onChange={(extra_apps) => onChange({ ...value, extra_apps })}
        />
      ) : null}
      {scope !== "org" ? (
        <AppsPicker
          label="Excluded apps"
          value={value.excluded_apps}
          onChange={(excluded_apps) => onChange({ ...value, excluded_apps })}
        />
      ) : null}
      <p className={styles.help}>
        Accounts and Organizations are always allowed. Exclusions win over every
        extra grant. Changes sign work accounts out of apps they can no longer
        use.
      </p>
    </>
  );
}
