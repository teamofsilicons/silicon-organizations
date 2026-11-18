"use client";
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, useAction, useMe } from "@/lib/api";
import {
  sharedFiles,
  useDebounced,
  usePeople,
  usePerson,
  type Person,
} from "@/lib/people";
import { PeoplePicker, PersonLabel } from "./people";
import {
  ActionLink,
  Button,
  Card,
  Heading,
  Input,
  Problem,
  Select,
} from "./parts";

export function Contacts() {
  const owner = useMe().data?.account.uuid;
  const client = useQueryClient();
  const connection = useQuery({
    queryKey: ["people", owner, "connection"],
    queryFn: () => api<{ connected: boolean }>("/contacts/connection"),
    enabled: !!owner,
  });
  const toggle = useAction<{ connected: boolean }>("/contacts/connection");
  const [query, setQuery] = useState("");
  const [offset, setOffset] = useState(0);
  const [editing, setEditing] = useState<Person | "new" | null>(null);
  const [notice, setNotice] = useState("");
  const settled = useDebounced(query);
  const list = usePeople(
    `/contacts?q=${encodeURIComponent(settled)}&limit=25&offset=${offset}`,
    connection.data?.connected,
  );
  const changeConnection = async (enabled: boolean) => {
    await toggle.mutateAsync({ enabled });
    await client.cancelQueries({ queryKey: ["people", owner] });
    client.removeQueries({ queryKey: ["people", owner], type: "inactive" });
    client.setQueryData(["people", owner, "connection"], {
      connected: enabled,
    });
    await client.invalidateQueries({ queryKey: ["people", owner] });
    setEditing(null);
    setNotice("");
  };
  return (
    <>
      <Heading
        title="Contacts"
        description="Use your Silicon Contacts address book with this account."
      />
      <Problem error={connection.error ?? toggle.error} />
      {connection.data?.connected ? (
        <>
          <Card>
            <div className="org-row">
              <h2 className="org-row-text">Saved contacts</h2>
              <Button
                size="sm"
                disabled={editing !== null}
                onClick={() => {
                  setEditing("new");
                  setNotice("");
                }}
              >
                Add contact
              </Button>
            </div>
            {editing && (
              <ContactEditor
                key={editing === "new" ? "new" : editing.uuid}
                existing={editing === "new" ? null : editing}
                close={() => setEditing(null)}
                done={() => {
                  setEditing(null);
                  setNotice("Contact saved in Silicon Contacts.");
                }}
              />
            )}
            {notice && <p role="status">{notice}</p>}
            <Input
              label="Find a contact"
              placeholder="Search by name or account ID"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setOffset(0);
              }}
            />
            <Problem error={list.error} />
            {list.isLoading && <p role="status">Loading contacts…</p>}
            {list.data && !list.data.total && (
              <p>
                {query
                  ? "No contacts match your search."
                  : "Your address book is empty."}
              </p>
            )}
            <ul className="org-list">
              {list.data?.items.map((p) => (
                <li className="org-row" key={p.uuid}>
                  <div className="org-row-text">
                    <PersonLabel person={p} />
                    <small>Trust {p.trust}</small>
                  </div>
                  <a
                    href={sharedFiles({ from: p.uuid })}
                    aria-label={`Files shared by ${p.display_name}`}
                  >
                    Shared files
                  </a>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={editing !== null}
                    onClick={() => {
                      setEditing(p);
                      setNotice("");
                    }}
                  >
                    Edit
                  </Button>
                </li>
              ))}
            </ul>
            <div className="org-actions">
              {offset > 0 && (
                <Button
                  variant="secondary"
                  onClick={() => setOffset(Math.max(0, offset - 25))}
                >
                  Previous
                </Button>
              )}
              {list.data?.next_offset != null && (
                <Button
                  variant="secondary"
                  onClick={() => setOffset(list.data!.next_offset!)}
                >
                  Next contacts
                </Button>
              )}
            </div>
          </Card>
          <Button
            variant="ghost"
            disabled={toggle.isPending}
            onClick={() => void changeConnection(false).catch(() => {})}
          >
            Disconnect Silicon Contacts
          </Button>
        </>
      ) : connection.data ? (
        <Card title="Connect Silicon Contacts">
          <p>
            Allow Organizations to read and save contacts, including their
            names, photos and trust levels.
          </p>
          <Button
            disabled={toggle.isPending}
            onClick={() => void changeConnection(true).catch(() => {})}
          >
            Connect Silicon Contacts
          </Button>
        </Card>
      ) : null}
      <SharedFiles />
    </>
  );
}
function ContactEditor({
  existing,
  close,
  done,
}: {
  existing: Person | null;
  close: () => void;
  done: () => void;
}) {
  const [id, setId] = useState(existing?.id ?? "");
  const [picked, setPicked] = useState<Person | null>(existing);
  const [name, setName] = useState(existing?.display_name ?? "");
  const [trust, setTrust] = useState<string | null>(
    existing ? String(existing.trust ?? 1) : null,
  );
  const exact = usePerson(id, !picked);
  const person = picked ?? exact.person;
  const save = useAction("/contacts");
  return (
    <form
      className="org-form"
      aria-busy={save.isPending}
      onSubmit={(e) => {
        e.preventDefault();
        if (person)
          void save
            .mutateAsync({
              id: person.uuid,
              name: name.trim() || person.display_name,
              trust: Number(trust ?? person.trust ?? 1),
            })
            .then(done)
            .catch(() => {});
      }}
    >
      {existing ? (
        <PersonLabel person={existing} />
      ) : (
        <PeoplePicker
          label="Carbon or Silicon"
          placeholder="c:handle or si:handle"
          required
          value={id}
          selected={picked}
          onChange={(value, p) => {
            setId(value);
            setPicked(p ?? null);
            setName(p?.display_name ?? "");
            setTrust(p ? String(p.trust ?? 1) : null);
          }}
        />
      )}
      <Input
        label="Saved name"
        value={name}
        placeholder={person?.display_name || "Name in your address book"}
        onChange={(e) => setName(e.target.value)}
        maxLength={200}
      />
      <Input
        label="Trust level"
        type="number"
        min={1}
        max={255}
        step={1}
        required
        value={trust ?? String(person?.trust ?? 1)}
        onChange={(e) => setTrust(e.target.value)}
        description="1 means in contacts, 2 means trusted. You can set a level up to 255."
      />
      <Problem error={save.error} />
      <div className="org-actions">
        <Button type="submit" disabled={!person || save.isPending}>
          Save contact
        </Button>
        <Button
          type="button"
          variant="ghost"
          onClick={close}
          disabled={save.isPending}
        >
          Cancel
        </Button>
      </div>
    </form>
  );
}
function SharedFiles() {
  const [filter, setFilter] = useState("all");
  const [trust, setTrust] = useState("");
  const [text, setText] = useState("");
  const [from, setFrom] = useState<Person | null>(null);
  const exact = usePerson(text, !from);
  const sender = from ?? exact.person;
  const valid =
    (!trust ||
      (Number.isInteger(Number(trust)) &&
        Number(trust) >= 1 &&
        Number(trust) <= 255)) &&
    (!text || sender);
  return (
    <Card title="Files shared with me">
      <div className="org-form">
        <PeoplePicker
          label="Shared by"
          placeholder="Anyone"
          value={text}
          selected={from}
          onChange={(v, p) => {
            setText(v);
            setFrom(p ?? null);
          }}
        />
        <Select
          label="Contact filter"
          value={filter}
          options={[
            { value: "all", label: "Everyone" },
            { value: "saved", label: "Saved contacts" },
            { value: "unsaved", label: "People outside my contacts" },
          ]}
          onValueChange={(v) => {
            setFilter(v);
            if (v === "unsaved") setTrust("");
          }}
        />
        <Input
          label="Minimum trust"
          placeholder="Any trust"
          value={trust}
          type="number"
          min={1}
          max={255}
          step={1}
          onChange={(e) => {
            setTrust(e.target.value);
            if (e.target.value) setFilter("saved");
          }}
        />
        {valid ? (
          <ActionLink
            variant="secondary"
            href={sharedFiles({
              from: sender?.uuid,
              contacts: filter === "all" ? undefined : filter,
              min_trust: trust,
            })}
          >
            View files in Briefcase
          </ActionLink>
        ) : (
          <Button variant="secondary" disabled>
            View files in Briefcase
          </Button>
        )}
      </div>
    </Card>
  );
}
