"use client";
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
import { AccountAvatar, Input, Problem, styles } from "./parts";

type Label = Pick<Account, "uuid" | "display_name" | "id" | "pfp_url">;

export function PersonLabel({ person }: { person: Omit<Label, "uuid"> }) {
  const name = person.display_name || person.id || "Account";
  return (
    <span className={styles.person}>
      <AccountAvatar person={person} />
      <span>
        <span className={styles.rowTitle}>{name}</span>
        {person.id && person.id !== name ? (
          <span className={styles.rowDetail}>{person.id}</span>
        ) : null}
      </span>
    </span>
  );
}
/** Members as this account knows them: the name and photo saved in their contacts, else the account's own. */
export function useKnown() {
  const saved = useSavedPeople().data;
  return <T extends Label>(member: T): T | Person =>
    saved?.[member.uuid] ?? member;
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
  // An email address needs no suggestion.
  const listed = open && !(allowEmail && value.includes("@") && !items.length);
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
      <div className={styles.field}>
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
          aria-expanded={listed}
          aria-controls={listed ? listId : undefined}
          aria-activedescendant={
            open && items[active] ? `${listId}-${active}` : undefined
          }
          onFocus={() => setOpen(true)}
          onChange={(event) => {
            onChange(event.target.value);
            setActive(-1);
            setOpen(true);
          }}
          onKeyDown={(event) => {
            if (event.key === "Escape" && open) {
              event.preventDefault();
              event.stopPropagation();
              setOpen(false);
              return;
            }
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              setOpen(true);
              if (items.length)
                setActive((index) =>
                  event.key === "ArrowDown"
                    ? (index + 1) % items.length
                    : index <= 0
                      ? items.length - 1
                      : index - 1,
                );
            } else if (event.key === "Enter" && open && items[active]) {
              event.preventDefault();
              choose(items[active]!);
            }
          }}
        />
        {listed ? (
          <div className={styles.suggestions}>
            <ul role="listbox" id={listId} aria-label="Suggestions">
              {items.map((person, index) => (
                <li
                  role="option"
                  id={`${listId}-${index}`}
                  key={person.uuid}
                  aria-selected={index === active}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => choose(person)}
                >
                  <PersonLabel person={person} />
                  {person.trust ? <small>Trust {person.trust}</small> : null}
                </li>
              ))}
            </ul>
            {suggestions.isFetching && !items.length ? (
              <small role="status">Finding people…</small>
            ) : null}
            {!suggestions.isFetching && !items.length && !suggestions.error ? (
              <small>No matching suggestions</small>
            ) : null}
            {suggestions.data?.contacts_status === "unavailable" ? (
              <small role="status">
                Saved contacts are temporarily unavailable.
              </small>
            ) : null}
            <Problem error={suggestions.error} />
          </div>
        ) : null}
      </div>
      {preview ? (
        <div className={styles.preview}>
          <PersonLabel person={preview} />
        </div>
      ) : null}
      {exact.error instanceof ApiError && exact.error.status === 404 ? (
        allowEmail && value.includes("@") ? (
          <p className={styles.help}>
            The invitation will go to this email address.
          </p>
        ) : null
      ) : (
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
  const member = members.find((item) => item.uuid === value);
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
      onChange={(raw, person) => {
        setText(person ? "" : raw);
        setPicked(person ?? null);
        onChange(person?.uuid ?? "");
      }}
    />
  );
}
