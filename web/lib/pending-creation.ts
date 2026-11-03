"use client";
import { useSyncExternalStore } from "react";
export interface PendingCreation {
  key: string;
  body: {
    org_id: string;
    name: string;
    handle: string;
    logo_id?: string;
    logo_url?: string | null;
  };
  createdAt: number;
}
const changed = "organizations:creation-changed";
function subscribe(callback: () => void) {
  window.addEventListener(changed, callback);
  window.addEventListener("storage", callback);
  return () => {
    window.removeEventListener(changed, callback);
    window.removeEventListener("storage", callback);
  };
}
export function usePendingCreation(account: string) {
  const storageKey = `organizations:pending-creation:${account}`;
  const raw = useSyncExternalStore(
    subscribe,
    () => {
      try {
        return sessionStorage.getItem(storageKey);
      } catch {
        return null;
      }
    },
    () => null,
  );
  let pending: PendingCreation | null = null;
  if (raw && raw.length < 16384) {
    try {
      const parsed = JSON.parse(raw);
      if (
        typeof parsed.key === "string" &&
        parsed.key.length <= 200 &&
        typeof parsed.createdAt === "number" &&
        typeof parsed.body?.org_id === "string" &&
        typeof parsed.body?.name === "string" &&
        typeof parsed.body?.handle === "string"
      )
        pending = parsed;
    } catch {
      /* Ignore malformed local state; never send it to the API. */
    }
  }
  function save(value: PendingCreation | null) {
    if (value) {
      const text = JSON.stringify(value);
      if (text.length >= 16384)
        throw new Error(
          "These organization details are too large. Shorten the name or image URL.",
        );
      sessionStorage.setItem(storageKey, text);
    } else sessionStorage.removeItem(storageKey);
    window.dispatchEvent(new Event(changed));
  }
  return { pending, save };
}
