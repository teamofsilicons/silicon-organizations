import type { MouseEvent } from "react";

export type Section =
  | "overview"
  | "members"
  | "teams"
  | "governance"
  | "access"
  | "logs"
  | "settings";

/** An address inside an organization, such as `/?org=acme&section=members&member=…`. */
export function orgHref(
  org: string,
  section: Section = "overview",
  open: { member?: string; team?: string } = {},
): string {
  const query = new URLSearchParams({ org });
  if (section !== "overview") query.set("section", section);
  for (const [key, value] of Object.entries(open))
    if (value) query.set(key, value);
  return `/?${query}`;
}
export const homeHref = "/";
export const contactsHref = "/?section=contacts";

/** Moves within the app. Next follows the browser's history, so the server is not asked for a page. */
export function go(href: string) {
  if (`${window.location.pathname}${window.location.search}` !== href)
    window.history.pushState(null, "", href);
}

/** One click handler for every in-app link; other links and modified clicks keep the browser's behavior. */
export function followLink(event: MouseEvent<HTMLElement>) {
  if (
    event.defaultPrevented ||
    event.button ||
    event.metaKey ||
    event.ctrlKey ||
    event.shiftKey ||
    event.altKey ||
    !(event.target instanceof Element)
  )
    return;
  const link = event.target.closest("a[href]");
  const href = link?.getAttribute("href") ?? "";
  if (href !== "/" && !href.startsWith("/?")) return;
  if (link!.getAttribute("target") || link!.hasAttribute("download")) return;
  event.preventDefault();
  go(href);
}
