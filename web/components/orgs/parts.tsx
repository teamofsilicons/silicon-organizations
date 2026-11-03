"use client";
import { useRef, useState, type ReactNode, type AnchorHTMLAttributes } from "react";
import { useQuery } from "@tanstack/react-query";
import { Building2, X } from "lucide-react";
import { Button } from "@/components/silicon-ui/button/button";
import buttonStyles from "@/components/silicon-ui/button/button.module.css";
import { Input } from "@/components/silicon-ui/input/input";
import { Select } from "@/components/silicon-ui/select/select";
import { Checkbox } from "@/components/silicon-ui/checkbox/checkbox";
import { Alert } from "@/components/silicon-ui/alert/alert";
import { api, message } from "@/lib/api";
import type { Settings, Team } from "@/lib/types";
export { Button, Input, Select, Checkbox, Alert };
export function ActionLink({
  variant = "primary",
  className,
  ...props
}: AnchorHTMLAttributes<HTMLAnchorElement> & {
  variant?: "primary" | "secondary";
}) {
  return (
    <a
      {...props}
      data-variant={variant}
      className={[
        buttonStyles.button,
        buttonStyles[variant],
        buttonStyles.md,
        className,
      ]
        .filter(Boolean)
        .join(" ")}
    />
  );
}
export function Problem({ error }: { error: unknown }) {
  return error ? (
    <Alert tone="danger" title="This could not be completed">
      {message(error)}
    </Alert>
  ) : null;
}
export function Card({
  children,
  title,
}: {
  children: ReactNode;
  title?: string;
}) {
  return (
    <section className="org-card" data-sq="surface">
      {title ? <h2>{title}</h2> : null}
      {children}
    </section>
  );
}
export function Heading({
  title,
  description,
  children,
  eyebrow,
}: {
  title: string;
  description?: string;
  children?: ReactNode;
  eyebrow?: string;
}) {
  return (
    <div className="org-heading">
      <div>
        {eyebrow ? <p className="eyebrow">{eyebrow}</p> : null}
        <h1 tabIndex={-1}>{title}</h1>
        {description ? <p>{description}</p> : null}
      </div>
      {children ? <div className="org-actions">{children}</div> : null}
    </div>
  );
}
export function Empty({
  title,
  children,
  action,
}: {
  title: string;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="org-empty">
      <Building2 size={32} />
      <h2>{title}</h2>
      <p>{children}</p>
      {action}
    </div>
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
export function Tag({ children }: { children: ReactNode }) {
  return <span className="org-tag">{children}</span>;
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
    <fieldset>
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
        <p className="org-help">No teams yet.</p>
      )}
    </fieldset>
  );
}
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
      api<
        | {
            items?: { app_id: string; name: string }[];
            apps?: { app_id: string; name: string }[];
          }
        | { app_id: string; name: string }[]
      >(`/apps?q=${encodeURIComponent(search)}`),
    enabled: !disabled && search.length > 0,
    staleTime: 30000,
  });
  const apps = Array.isArray(results.data)
    ? results.data
    : (results.data?.items ?? results.data?.apps ?? []);
  const available = apps.filter((app) => !value.includes(app.app_id)).slice(0, 8);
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
    <div className="org-form">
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
        description="Choose a catalog result, or enter an exact app ID and choose Add. You can also press Enter to add an exact ID."
      />
      {value.length ? (
        <div className="org-tags">
          {value.map((id) => (
            <Button
              key={id}
              type="button"
              variant="secondary"
              size="sm"
              disabled={disabled}
              onClick={() => {
                onChange(value.filter((item) => item !== id));
                setNotice(`Removed ${id} from your selection.`);
                input.current?.focus();
              }}
            >
              {id}
              <X size={12} />
              <span className="sr-only">Remove {id}</span>
            </Button>
          ))}
        </div>
      ) : null}
      {notice ? (
        <p className="org-help" role="status">{notice}</p>
      ) : null}
      {search ? (
        <div className="org-app-results">
          {available.map((app) => (
            <Button
              key={app.app_id}
              type="button"
              variant="ghost"
              size="sm"
              disabled={disabled}
              onClick={() => add(app.app_id)}
            >
              {app.name}
              <small>{app.app_id}</small>
            </Button>
          ))}
          {results.isLoading ? (
            <p className="org-help" role="status">Searching apps…</p>
          ) : null}
          {!results.isFetching && results.isSuccess && !available.length ? (
            <p className="org-help" role="status">
              {apps.length || alreadySelected
                ? "Matching apps are already selected."
                : `No catalog apps found for “${search}”. Try another name or add an exact app ID.`}
            </p>
          ) : null}
          {exactId && !alreadySelected ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={disabled}
              onClick={() => add(exactId)}
            >
              Add exact ID: {exactId}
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
    <div className="org-form">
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
      <p className="org-help">
        Accounts and Organizations are always allowed. Exclusions win over every
        extra grant. Changes sign work accounts out of apps they can no longer
        use.
      </p>
    </div>
  );
}
