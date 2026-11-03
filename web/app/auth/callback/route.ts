import { cookies } from "next/headers";
import { NextResponse } from "next/server";
import { apiOrigin, publicOrigin, safeReturn } from "@/lib/server/config";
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
    return NextResponse.redirect(new URL("/?signin=expired", publicOrigin()));
  if (query.has("error")) {
    await clearFlow();
    return NextResponse.redirect(new URL("/?signin=cancelled", publicOrigin()));
  }
  const code = query.get("code");
  if (!code)
    return NextResponse.redirect(new URL("/?signin=missing", publicOrigin()));
  try {
    const response = await fetch(`${apiOrigin()}/v1/auth/code`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "Idempotency-Key": flow.state,
      },
      body: JSON.stringify({
        code,
        redirect_uri: `${publicOrigin()}/auth/callback`,
        code_verifier: flow.verifier,
      }),
      cache: "no-store",
      signal: AbortSignal.timeout(15000),
    });
    if (!response.ok)
      return NextResponse.redirect(new URL("/?signin=failed", publicOrigin()));
    await createSession(await response.json());
    await clearFlow();
    return NextResponse.redirect(
      new URL(safeReturn(flow.returnTo), publicOrigin()),
    );
  } catch {
    return NextResponse.redirect(
      new URL("/?signin=unavailable", publicOrigin()),
    );
  }
}
