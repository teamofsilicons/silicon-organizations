import { dehydrate, QueryClient } from "@tanstack/react-query";
import { organizationsBackend } from "./endpoints";
import { accessToken } from "./session";

class SignedOut extends Error {}

/**
 * Reads what the first page needs before it is sent. Null when the session has ended. Any other failure leaves the
 * data out, and the page asks for it again itself.
 */
export async function preload(org?: string) {
  const client = new QueryClient();
  try {
    const token = await accessToken();
    if (!token) return null;
    const read = async (path: string) => {
      const response = await fetch(`${organizationsBackend()}/v1${path}`, {
        headers: {
          Accept: "application/json",
          Authorization: `Bearer ${token}`,
        },
        cache: "no-store",
        signal: AbortSignal.timeout(4000),
      });
      if (response.status === 401) throw new SignedOut();
      if (!response.ok) throw new Error(`The API answered ${response.status}.`);
      return response.json();
    };
    const [me, detail] = await Promise.allSettled([
      read("/me"),
      org ? read(`/orgs/${encodeURIComponent(org)}`) : Promise.resolve(null),
    ]);
    if (me.status === "rejected" && me.reason instanceof SignedOut) return null;
    if (me.status === "fulfilled") client.setQueryData(["me"], me.value);
    if (org && detail.status === "fulfilled")
      client.setQueryData(["org", org], detail.value);
  } catch {
    // The session store or the API is unavailable for now.
  }
  return dehydrate(client);
}
