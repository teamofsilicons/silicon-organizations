import { NextResponse } from "next/server";
import { sameOrigin } from "@/lib/server/config";
import { organizationsBackend, organizationsPages } from "@/lib/server/endpoints";
import { accessToken, revokeSession } from "@/lib/server/session";
export async function POST(request: Request) {
  if (!sameOrigin(request))
    return Response.json(
      {
        error: {
          message: "This sign-out must come from Silicon Organizations.",
        },
      },
      { status: 403 },
    );
  try {
    const token = await accessToken();
    if (token) {
      const response = await fetch(`${organizationsBackend()}/v1/auth/logout`, {
        method: "POST",
        headers: {
          Authorization: `Bearer ${token}`,
          "Idempotency-Key": crypto.randomUUID(),
          "Content-Type": "application/json",
        },
        body: "{}",
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (!response.ok && response.status !== 401)
        return Response.json(
          {
            error: {
              message: "Sign-out could not be completed. Retry in a moment.",
            },
          },
          { status: 503 },
        );
    }
    await revokeSession();
    return NextResponse.redirect(new URL("/", organizationsPages()), 303);
  } catch {
    return Response.json(
      {
        error: {
          message:
            "Sign-out could not be completed. Retry in a moment. Your session has been kept.",
        },
      },
      { status: 503 },
    );
  }
}
