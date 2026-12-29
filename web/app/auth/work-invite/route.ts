import { toBackend } from "@/lib/server/endpoints";

/** Accounts' invitation page posts here. The browser sends the same form on; the backend checks where it came from. */
export function POST() {
  return toBackend("/v1/session/work-invite");
}
