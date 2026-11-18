"use client";
import Image from "next/image";
import { useEffect, useId, useState } from "react";
import { ApiError } from "@/lib/api";
import {
  useDebounced,
  usePeople,
  usePerson,
  useSavedPeople,
  type Person,
} from "@/lib/people";
import type { Account } from "@/lib/types";
import { Input, Problem } from "./parts";
import styles from "./people.module.css";

type Label = Pick<Account, "display_name" | "id" | "pfp_url"> & {
  account_pfp_url?: string | null;
};
export function PersonLabel({ person }: { person: Label }) {
  const [failed, setFailed] = useState<string[]>([]);
  const name = person.display_name || person.id || "Account";
  const photo = [person.pfp_url, person.account_pfp_url].find(
    (url) => url && !failed.includes(url),
  );
  const src = photo?.startsWith("/v1/contacts/photos/")
    ? photo.replace("/v1/", "/api/orgs/")
    : photo;
  return (
    <span className={styles.person}>
      <span className={styles.avatar} aria-hidden="true">
        {src ? (
          <Image
            unoptimized
            src={src}
            alt=""
            width={36}
            height={36}
            referrerPolicy="no-referrer"
            onError={() => setFailed((values) => [...values, photo!])}
          />
        ) : (
          name
            .trim()
            .split(/\s+/)
            .slice(0, 2)
            .map((part) => part[0]?.toUpperCase())
            .join("")
        )}
      </span>
      <span className={styles.identity}>
        <strong>{name}</strong>
        {person.id && person.id !== name && <small>{person.id}</small>}
      </span>
    </span>
  );
}
export function MemberLabel({ member }: { member: Account }) {
  const saved = useSavedPeople();
  return <PersonLabel person={saved.data?.[member.uuid] ?? member} />;
}
type Props = {
  label: string;
  value: string;
  onChange: (value: string, person?: Person) => void;
  kind?: Person["kind"];
  org?: string;
  membersOnly?: boolean;
  excludeTeam?: string;
  excludeOwners?: boolean;
  personal?: boolean;
  required?: boolean;
  placeholder?: string;
  id?: string;
  pattern?: string;
  selected?: Person | null;
  allowEmail?: boolean;
};
export function PeoplePicker({
  label,
  value,
  onChange,
  kind,
  org,
  membersOnly,
  excludeTeam,
  excludeOwners,
  personal,
  required,
  placeholder,
  id,
  pattern,
  selected,
  allowEmail,
}: Props) {
  const listId = useId();
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const settled = useDebounced(value);
  const params = new URLSearchParams({ q: settled, limit: "12" });
  if (org) params.set("org", org);
  if (membersOnly) params.set("scope", "members");
  if (kind) params.set("kind", kind);
  if (personal) params.set("personal", "true");
  if (excludeTeam) params.set("exclude_team", excludeTeam);
  if (excludeOwners) params.set("exclude_owners", "true");
  const suggestions = usePeople(`/people?${params}`, open);
  const exact = usePerson(value, !membersOnly && !selected);
  const preview =
    selected ??
    (exact.person &&
    (!personal || !exact.person.id.includes(".")) &&
    (!kind || exact.person.kind === kind)
      ? exact.person
      : undefined);
  const items = settled === value.trim() ? (suggestions.data?.items ?? []) : [];
  useEffect(() => {
    if (open && active >= 0)
      document
        .getElementById(`${listId}-${active}`)
        ?.scrollIntoView({ block: "nearest" });
  }, [open, active, listId]);
  const choose = (person: Person) => {
    onChange(person.id, person);
    setOpen(false);
    setActive(-1);
  };
  return (
    <div
      className={styles.picker}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false);
      }}
    >
      <Input
        id={id}
        label={label}
        value={value}
        required={required}
        placeholder={placeholder}
        maxLength={320}
        pattern={pattern}
        autoComplete="off"
        role="combobox"
        aria-autocomplete="list"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-activedescendant={
          open && items[active] ? `${listId}-${active}` : undefined
        }
        onFocus={() => setOpen(true)}
        onChange={(e) => {
          onChange(e.target.value);
          setActive(-1);
          setOpen(true);
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape" && open) {
            e.preventDefault();
            e.stopPropagation();
            setOpen(false);
            return;
          }
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setOpen(true);
            if (items.length)
              setActive((i) =>
                e.key === "ArrowDown"
                  ? (i + 1) % items.length
                  : i <= 0
                    ? items.length - 1
                    : i - 1,
              );
          } else if (e.key === "Enter" && open && items[active]) {
            e.preventDefault();
            choose(items[active]!);
          }
        }}
      />
      {open && (
        <div className={styles.menu}>
          <ul role="listbox" id={listId} aria-label={label}>
            {items.map((person, i) => (
              <li
                role="option"
                id={`${listId}-${i}`}
                key={person.uuid}
                aria-selected={i === active}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => choose(person)}
              >
                <PersonLabel person={person} />
                {person.trust && <small>Trust {person.trust}</small>}
              </li>
            ))}
          </ul>
          {suggestions.isFetching && !items.length && (
            <small role="status">Finding people…</small>
          )}
          {!suggestions.isFetching && !items.length && !suggestions.error && (
            <small>No matching suggestions</small>
          )}
          {suggestions.data?.contacts_status === "unavailable" && (
            <small role="status">
              Saved contacts are temporarily unavailable.
            </small>
          )}
          <Problem error={suggestions.error} />
        </div>
      )}
      {preview && (
        <div className={styles.preview}>
          <PersonLabel person={preview} />
        </div>
      )}
      {exact.error instanceof ApiError &&
        exact.error.status === 404 &&
        allowEmail &&
        value.includes("@") && (
          <small className="org-help">
            The invitation will go to this email address.
          </small>
        )}
      {exact.error &&
        !(exact.error instanceof ApiError && exact.error.status === 404) && (
          <Problem error={exact.error} />
        )}
    </div>
  );
}

export function MemberPicker({
  label,
  org,
  value,
  onChange,
  members,
  excludeTeam,
  excludeOwners,
  placeholder,
}: {
  label: string;
  org: string;
  value: string;
  onChange: (uuid: string) => void;
  members: Account[];
  excludeTeam?: string;
  excludeOwners?: boolean;
  placeholder?: string;
}) {
  const [text, setText] = useState("");
  const [picked, setPicked] = useState<Person | null>(null);
  const member = members.find((m) => m.uuid === value);
  const selected = picked && picked.uuid === value ? picked : null;
  return (
    <PeoplePicker
      label={label}
      org={org}
      membersOnly
      excludeTeam={excludeTeam}
      excludeOwners={excludeOwners}
      value={selected?.id ?? member?.id ?? text}
      selected={selected}
      placeholder={placeholder ?? "Search members"}
      onChange={(raw, p) => {
        setText(p ? "" : raw);
        setPicked(p ?? null);
        onChange(p?.uuid ?? "");
      }}
    />
  );
}
