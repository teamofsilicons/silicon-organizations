import { NextResponse } from "next/server";
import {
  accountsPages,
  organizationsBackend,
  organizationsPages,
} from "@/lib/server/endpoints";
import { createSession } from "@/lib/server/session";
export async function POST(request: Request) {
  // An unknown Accounts address refuses the request, like a wrong one.
  const accounts = await accountsPages().catch(() => null);
  if (!accounts || request.headers.get("origin") !== accounts)
    return Response.json(
      {
        error: {
          message: "This invitation must be verified by Silicon Accounts.",
        },
      },
      { status: 403 },
    );
  const form = await request.formData();
  const id = form.get("invitation_id"),
    proof = form.get("invitation_proof");
  if (
    typeof id !== "string" ||
    !/^[a-zA-Z0-9_-]+$/.test(id) ||
    typeof proof !== "string" ||
    !proof ||
    proof.length > 4096
  )
    return Response.json(
      { error: { message: "This invitation proof is invalid." } },
      { status: 400 },
    );
  try {
    const response = await fetch(
      `${organizationsBackend()}/v1/invites/${encodeURIComponent(id)}/accept`,
      {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": `work-invite-${id}`,
        },
        body: JSON.stringify({ invitation_proof: proof }),
        cache: "no-store",
        signal: AbortSignal.timeout(30000),
      },
    );
    if (!response.ok)
      return NextResponse.redirect(
        new URL(
          `/invites/${encodeURIComponent(id)}?accept=failed`,
          organizationsPages(),
        ),
        303,
      );
    const result = await response.json();
    if (result.tokens) await createSession(result.tokens);
    const returnTo = `/?org=${encodeURIComponent(result.org_id)}`;
    return NextResponse.redirect(
      new URL(
        result.tokens
          ? returnTo
          : `/auth/start?return_to=${encodeURIComponent(returnTo)}`,
        organizationsPages(),
      ),
      303,
    );
  } catch {
    return NextResponse.redirect(
      new URL(
        `/invites/${encodeURIComponent(id)}?accept=unavailable`,
        organizationsPages(),
      ),
      303,
    );
  }
}
