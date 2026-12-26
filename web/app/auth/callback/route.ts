import { cookies } from "next/headers";
import { NextResponse } from "next/server";
import { safeReturn } from "@/lib/server/config";
import { organizationsBackend, organizationsPages } from "@/lib/server/endpoints";
import {
  FLOW_COOKIE,
  clearFlow,
  createSession,
  unseal,
} from "@/lib/server/session";
export async function GET(request: Request) {
  const query = new URL(request.url).searchParams;
  const raw = (await cookies()).get(FLOW_COOKIE)?.value;
  const flow = raw
    ? await unseal<{
        state: string;
        verifier: string;
        returnTo: string;
        expires: number;
      }>(raw)
    : null;
  if (!flow || flow.expires < Date.now() || flow.state !== query.get("state"))
    return NextResponse.redirect(new URL("/?signin=expired", organizationsPages()));
  if (query.has("error")) {
    await clearFlow();
    return NextResponse.redirect(new URL("/?signin=cancelled", organizationsPages()));
  }
  const code = query.get("code");
  if (!code)
    return NextResponse.redirect(new URL("/?signin=missing", organizationsPages()));
  try {
    const response = await fetch(`${organizationsBackend()}/v1/auth/code`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "Idempotency-Key": flow.state,
      },
      body: JSON.stringify({
        code,
        redirect_uri: `${organizationsPages()}/auth/callback`,
        code_verifier: flow.verifier,
      }),
      cache: "no-store",
      signal: AbortSignal.timeout(15000),
    });
    if (!response.ok)
      return NextResponse.redirect(new URL("/?signin=failed", organizationsPages()));
    await createSession(await response.json());
    await clearFlow();
    return NextResponse.redirect(
      new URL(safeReturn(flow.returnTo), organizationsPages()),
    );
  } catch {
    return NextResponse.redirect(
      new URL("/?signin=unavailable", organizationsPages()),
    );
  }
}
