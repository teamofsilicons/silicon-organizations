"use client";
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, useMe } from "./api";

export type Person = {
  uuid: string;
  id: string;
  kind: "carbon" | "silicon";
  display_name: string;
  account_name: string;
  pfp_url: string | null;
  account_pfp_url: string | null;
  trust: number | null;
  sent: number;
  received: number;
  last_invited_at: number | null;
};
export type PeoplePage = {
  items: Person[];
  total: number;
  next_offset: number | null;
  contacts_status?: "connected" | "disconnected" | "unavailable";
  connected?: boolean;
};
export function useDebounced(value: string) {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value.trim()), 180);
    return () => clearTimeout(timer);
  }, [value]);
  return settled;
}
export function usePeople(path: string, enabled = true) {
  const owner = useMe().data?.account.uuid;
  return useQuery({
    queryKey: ["people", owner, path],
    queryFn: ({ signal }) => api<PeoplePage>(path, { signal }),
    enabled: Boolean(owner) && enabled,
    retry: false,
  });
}
export function usePerson(value: string, enabled = true) {
  const owner = useMe().data?.account.uuid;
  const settled = useDebounced(value);
  const exact =
    /^(?:c|si):[a-z\d_-]{3,30}(?:\.[a-z\d_-]{3,30})?$/i.test(settled) ||
    /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(settled) ||
    /^[a-f\d-]{36}$/i.test(settled);
  const ready = enabled && exact && settled === value.trim() && Boolean(owner);
  const query = useQuery({
    queryKey: ["people", owner, "resolve", settled],
    queryFn: ({ signal }) =>
      api<Person>(`/people/resolve?id=${encodeURIComponent(settled)}`, {
        signal,
      }),
    enabled: ready,
    retry: false,
  });
  return {
    person: ready ? query.data : undefined,
    error: ready ? query.error : null,
  };
}
export function useSavedPeople() {
  const owner = useMe().data?.account.uuid;
  return useQuery({
    queryKey: ["people", owner, "saved"],
    queryFn: async ({ signal }) => {
      const people: Record<string, Person> = {};
      let offset: number | null = 0;
      do {
        const page: PeoplePage = await api(
          `/contacts?limit=200&offset=${offset}`,
          { signal },
        );
        for (const person of page.items) people[person.uuid] = person;
        offset = page.next_offset;
      } while (offset !== null);
      return people;
    },
    enabled: Boolean(owner),
    staleTime: 300000,
    retry: false,
  });
}
export function sharedFiles(
  params: { from?: string; contacts?: string; min_trust?: string } = {},
) {
  const url = new URL("https://briefcase.teamofsilicons.com/shared");
  for (const [key, value] of Object.entries(params))
    if (value) url.searchParams.set(key, value);
  return url.toString();
}
