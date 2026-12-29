import { backendUrl } from "./backend";

/** Reconnecting transport for one account and one org. Never caches event data. */
export interface LiveSource {
  addEventListener(type: string, listener: (event: MessageEvent) => void): void;
  close(): void;
}
/** The backend gives an address that opens one stream, once. */
async function open(org: string): Promise<LiveSource> {
  const response = await fetch(
    backendUrl(`/v1/orgs/${encodeURIComponent(org)}/events/tickets`),
    { method: "POST", credentials: "include" },
  );
  if (!response.ok) throw new Error(`No live updates (${response.status}).`);
  const { url } = await response.json();
  return new EventSource(url);
}
export function startLiveStream(options: {
  org: string;
  account: string;
  refresh: () => void;
  closed: () => void;
  accountChanged: () => void;
  source?: (org: string) => Promise<LiveSource>;
}) {
  let source: LiveSource | null = null;
  let stopped = false;
  let connected = false;
  let failures = 0;
  let openedAt = 0;
  let reconnect: ReturnType<typeof setTimeout> | undefined;
  let refreshTimer: ReturnType<typeof setTimeout> | undefined;
  const refresh = () => {
    if (stopped || refreshTimer) return;
    refreshTimer = setTimeout(() => {
      refreshTimer = undefined;
      if (!stopped) options.refresh();
    }, 150);
  };
  // A backend that stops sends every viewer away at once, so nobody may come back at the same moment.
  const retry = (normal = false) => {
    if (stopped || reconnect) return;
    source?.close();
    source = null;
    connected = false;
    if (openedAt && Date.now() - openedAt >= 60000) failures = 0;
    const wait = 1000 * 2 ** Math.min(failures, 5);
    const delay = normal && !failures ? 250 + Math.random() * 2750 : Math.min(30000, wait * (1 + Math.random() / 4));
    failures++;
    reconnect = setTimeout(() => { reconnect = undefined; connect(); }, delay);
  };
  function connect() {
    if (stopped) return;
    (options.source ?? open)(options.org).then(listen, () => retry());
  }
  function listen(current: LiveSource) {
    if (stopped) return current.close();
    source = current;
    const on = (name: string, handler: (event: MessageEvent) => void) => {
      current.addEventListener(name, (event) => {
        if (!stopped && source === current) handler(event);
      });
    };
    on("ready", (event) => {
      let data;
      try { data = JSON.parse(event.data); } catch { retry(); return; }
      if (data.account_uuid !== options.account || data.org_id !== options.org) {
        stop(); options.accountChanged(); return;
      }
      if (typeof data.session_id !== "string" || !data.session_id) { retry(); return; }
      connected = true;
      openedAt = Date.now();
      // A new receiver has no replay guarantee. Always reconcile after ready.
      refresh();
    });
    on("refresh", refresh);
    on("reconnect", () => retry(true));
    on("unavailable", () => retry());
    on("error", () => retry());
    on("closed", () => { stop(); options.closed(); });
  }
  // If Ting or the transport is unavailable, ordinary authorized reads still work.
  const fallback = setInterval(() => { if (!connected) refresh(); }, 30000);
  function stop() {
    stopped = true;
    source?.close();
    source = null;
    clearTimeout(reconnect);
    clearTimeout(refreshTimer);
    clearInterval(fallback);
  }
  connect();
  return stop;
}
