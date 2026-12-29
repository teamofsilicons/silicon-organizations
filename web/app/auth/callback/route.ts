import { toBackend } from "@/lib/server/endpoints";

/** Accounts knows this address. The backend finishes the sign-in. */
export function GET(request: Request) {
  return toBackend("/v1/session/callback", request);
}
