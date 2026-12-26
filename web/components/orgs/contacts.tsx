"use client";
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ContactRound, Plus, Unplug } from "lucide-react";
import { Dialog, DialogContent } from "@teamofsilicons/silicon-ui/dialog";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { SearchField } from "@teamofsilicons/silicon-ui/search-field";
import { useToastStack } from "@teamofsilicons/silicon-ui/toast-stack";
import { api, useAction, useMe } from "@/lib/api";
import {
  sharedFiles,
  useDebounced,
  usePeople,
  usePerson,
  type Person,
} from "@/lib/people";
import {
  AccountAvatar,
  Button,
  ButtonLink,
  Input,
  Lead,
  Loading,
  Page,
  Problem,
  Row,
  Section,
  Select,
  styles,
  Tile,
} from "./parts";
import { PeoplePicker, PersonLabel } from "./people";

export function Contacts({ briefcase }: { briefcase: string }) {
  const owner = useMe().data?.account.uuid;
  const client = useQueryClient();
  const { toast } = useToastStack();
  const connection = useQuery({
    queryKey: ["people", owner, "connection"],
    queryFn: () => api<{ connected: boolean }>("/contacts/connection"),
    enabled: !!owner,
  });
  const connected = connection.data?.connected;
  const toggle = useAction<{ connected: boolean }>("/contacts/connection");
  const [query, setQuery] = useState("");
  const [offset, setOffset] = useState(0);
  const [editing, setEditing] = useState<Person | "new" | null>(null);
  const settled = useDebounced(query);
  const list = usePeople(
    `/contacts?q=${encodeURIComponent(settled)}&limit=25&offset=${offset}`,
    connected,
  );
  const connect = async (enabled: boolean) => {
    await toggle.mutateAsync({ enabled });
    await client.cancelQueries({ queryKey: ["people", owner] });
    client.removeQueries({ queryKey: ["people", owner], type: "inactive" });
    client.setQueryData(["people", owner, "connection"], {
      connected: enabled,
    });
    await client.invalidateQueries({ queryKey: ["people", owner] });
    setEditing(null);
  };
  return (
    <>
      <PageBar
        title="Contacts"
        actions={
          connected ? (
            <Button size="sm" onClick={() => setEditing("new")}>
              <Plus size={16} aria-hidden="true" />
              Add contact
            </Button>
          ) : undefined
        }
      />
      <Page>
        <Lead>Use your Silicon Contacts address book with this account.</Lead>
        <Problem error={connection.error ?? toggle.error} />
        {connection.isLoading ? <Loading label="Loading contacts" /> : null}
        {connected ? (
          <>
            <div className={styles.toolbar}>
              <SearchField
                hideLabel
                label="Find a contact"
                placeholder="Search by name or account ID"
                value={query}
                onValueChange={(next) => {
                  setQuery(next);
                  setOffset(0);
                }}
              />
            </div>
            <Problem error={list.error} />
            {list.isLoading ? <Loading label="Loading contacts" /> : null}
            {list.data ? (
              <Section title="Saved contacts" count={list.data.total}>
                {list.data.items.length ? (
                  list.data.items.map((person) => (
                    <Row
                      key={person.uuid}
                      wide
                      lead={<AccountAvatar person={person} />}
                      title={person.display_name}
                      detail={`${person.id} · Trust ${person.trust}`}
                    >
                      <ButtonLink
                        size="sm"
                        variant="ghost"
                        href={sharedFiles(briefcase, { from: person.uuid })}
                        aria-label={`Files shared by ${person.display_name}`}
                      >
                        Shared files
                      </ButtonLink>
                      <Button
                        variant="secondary"
                        size="sm"
                        aria-label={`Edit ${person.display_name}`}
                        onClick={() => setEditing(person)}
                      >
                        Edit
                      </Button>
                    </Row>
                  ))
                ) : (
                  <Row
                    title={
                      query
                        ? "No contacts match your search."
                        : "Your address book is empty."
                    }
                  />
                )}
              </Section>
            ) : null}
            {offset > 0 || list.data?.next_offset != null ? (
              <div className={styles.more}>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={offset === 0}
                  onClick={() => setOffset(Math.max(0, offset - 25))}
                >
                  Previous
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={list.data?.next_offset == null}
                  onClick={() => setOffset(list.data!.next_offset!)}
                >
                  Next contacts
                </Button>
              </div>
            ) : null}
          </>
        ) : null}
        <SharedFiles briefcase={briefcase} />
        {connection.data ? (
          <Section title="Silicon Contacts">
            <Row
              wide
              lead={
                <Tile>
                  {connected ? (
                    <Unplug size={16} />
                  ) : (
                    <ContactRound size={16} />
                  )}
                </Tile>
              }
              title={connected ? "Connected" : "Connect Silicon Contacts"}
              detail={
                connected
                  ? "Names, photos and trust levels show across Organizations."
                  : "Lets Organizations read and save names, photos and trust levels."
              }
            >
              <Button
                size="sm"
                variant={connected ? "secondary" : "primary"}
                loading={toggle.isPending}
                aria-label={
                  connected
                    ? "Disconnect Silicon Contacts"
                    : "Connect Silicon Contacts"
                }
                onClick={() => void connect(!connected).catch(() => {})}
              >
                {connected ? "Disconnect" : "Connect"}
              </Button>
            </Row>
          </Section>
        ) : null}
      </Page>
      <Dialog
        open={editing !== null}
        onOpenChange={(open) => {
          if (!open) setEditing(null);
        }}
      >
        <DialogContent
          title={editing === "new" ? "Add a contact" : "Edit contact"}
        >
          {editing ? (
            <ContactEditor
              key={editing === "new" ? "new" : editing.uuid}
              existing={editing === "new" ? null : editing}
              close={() => setEditing(null)}
              done={() => {
                setEditing(null);
                toast({ type: "success", title: "Contact saved" });
              }}
            />
          ) : null}
        </DialogContent>
      </Dialog>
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
      className={styles.form}
      aria-busy={save.isPending}
      onSubmit={(event) => {
        event.preventDefault();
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
          onChange={(value, next) => {
            setId(value);
            setPicked(next ?? null);
            setName(next?.display_name ?? "");
            setTrust(next ? String(next.trust ?? 1) : null);
          }}
        />
      )}
      <Input
        label="Saved name"
        value={name}
        placeholder={person?.display_name || "Name in your address book"}
        onChange={(event) => setName(event.target.value)}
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
        onChange={(event) => setTrust(event.target.value)}
        description="1 means in contacts, 2 means trusted. You can set a level up to 255."
      />
      <Problem error={save.error} />
      <div className={styles.formActions}>
        <Button
          type="button"
          variant="secondary"
          onClick={close}
          disabled={save.isPending}
        >
          Cancel
        </Button>
        <Button type="submit" disabled={!person} loading={save.isPending}>
          Save contact
        </Button>
      </div>
    </form>
  );
}
function SharedFiles({ briefcase }: { briefcase: string }) {
  const [filter, setFilter] = useState("all");
  const [trust, setTrust] = useState("");
  const [text, setText] = useState("");
  const [from, setFrom] = useState<Person | null>(null);
  const exact = usePerson(text, !from);
  const sender = from ?? exact.person;
  const level = Number(trust);
  const valid =
    (!trust || (Number.isInteger(level) && level >= 1 && level <= 255)) &&
    (!text || sender);
  return (
    <Section
      title="Files shared with me"
      description="Opens Briefcase with only the files you want to see."
      box
    >
      <div className={styles.filters}>
        <PeoplePicker
          label="Shared by"
          placeholder="Anyone"
          value={text}
          selected={from}
          onChange={(value, person) => {
            setText(value);
            setFrom(person ?? null);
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
          onValueChange={(value) => {
            setFilter(value);
            if (value === "unsaved") setTrust("");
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
          onChange={(event) => {
            setTrust(event.target.value);
            if (event.target.value) setFilter("saved");
          }}
        />
      </div>
      <div className={styles.formActions}>
        {valid ? (
          <ButtonLink
            size="sm"
            variant="secondary"
            href={sharedFiles(briefcase, {
              from: sender?.uuid,
              contacts: filter === "all" ? undefined : filter,
              min_trust: trust,
            })}
          >
            View files in Briefcase
          </ButtonLink>
        ) : (
          <Button size="sm" variant="secondary" disabled>
            View files in Briefcase
          </Button>
        )}
      </div>
    </Section>
  );
}
