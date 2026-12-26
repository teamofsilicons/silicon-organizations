import { createHash, randomBytes } from "node:crypto";
import { cookies } from "next/headers";
import { NextResponse } from "next/server";
import { appId, safeReturn } from "@/lib/server/config";
import { accountsPages, organizationsPages } from "@/lib/server/endpoints";
import { FLOW_COOKIE, cookieOptions, seal } from "@/lib/server/session";
export async function GET(request: Request) {
  const query = new URL(request.url).searchParams;
  const accounts = await accountsPages().catch(() => null);
  if (!accounts)
    return NextResponse.redirect(
      new URL("/?signin=unavailable", organizationsPages()),
    );
  const state = randomBytes(32).toString("base64url"),
    verifier = randomBytes(48).toString("base64url");
  (await cookies()).set(
    FLOW_COOKIE,
    await seal({
      state,
      verifier,
      returnTo: safeReturn(query.get("return_to")),
      expires: Date.now() + 600000,
    }),
    { ...cookieOptions(), maxAge: 600 },
  );
  const url = new URL("/authorize", accounts);
  for (const [key, value] of Object.entries({
    client_id: appId,
    response_type: "code",
    redirect_uri: `${organizationsPages()}/auth/callback`,
    state,
    code_challenge: createHash("sha256").update(verifier).digest("base64url"),
    code_challenge_method: "S256",
  }))
    url.searchParams.set(key, value);
  if (query.get("switch") === "1") url.searchParams.set("prompt", "login");
  return NextResponse.redirect(url);
}
