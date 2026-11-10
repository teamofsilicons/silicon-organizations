import { apiOrigin, sameOrigin } from "@/lib/server/config";
import { accessToken, createSession } from "@/lib/server/session";
type Context = { params: Promise<{ path: string[] }> };
async function proxy(request: Request, context: Context) {
  const { path } = await context.params;
  const live = request.method === "GET" && path.length === 3 && path[0] === "orgs" && path[2] === "events";
  if (live && ((request.headers.has("Origin") && !sameOrigin(request)) ||
    ["cross-site", "same-site"].includes(request.headers.get("Sec-Fetch-Site") ?? "")))
    return Response.json({ error: { message: "Open live updates from Organizations." } }, { status: 403 });
  if (
    path.some(
      (segment) =>
        segment === "." ||
        segment === ".." ||
        !/^[a-zA-Z0-9_.-]+$/.test(segment),
    ) ||
    ["internal", "auth", "dev"].includes(path[0] ?? "")
  )
    return Response.json(
      { error: { message: "This endpoint is unavailable in the browser." } },
      { status: 404 },
    );
  if (!["GET", "HEAD"].includes(request.method) && !sameOrigin(request))
    return Response.json(
      {
        error: { message: "This action must come from Silicon Organizations." },
      },
      { status: 403 },
    );
  try {
    const publicLogo =
      request.method === "GET" && path[0] === "logos" && path.length === 2;
    const token = publicLogo ? null : await accessToken();
    const publicRead =
      publicLogo ||
      (request.method === "GET" &&
        (path[0] === "meta" ||
          (path[0] === "invites" && path.length === 2) ||
          (path[0] === "orgs" && path[1] === "availability")));
    if (!token && !publicRead)
      return Response.json(
        { error: { code: "unauthenticated", message: "Sign in to continue." } },
        { status: 401 },
      );
    const headers = new Headers({ Accept: live ? "text/event-stream" : "application/json" });
    if (token) headers.set("Authorization", `Bearer ${token}`);
    const key = request.headers.get("Idempotency-Key");
    if (key) headers.set("Idempotency-Key", key);
    if (request.headers.has("Content-Type"))
      headers.set("Content-Type", request.headers.get("Content-Type")!);
    const url = new URL(
      `/v1/${path.map(encodeURIComponent).join("/")}`,
      apiOrigin(),
    );
    url.search = new URL(request.url).search;
    const limit =
      path[0] === "logos" && path.length === 1 ? 2 * 1024 * 1024 : 1024 * 1024;
    const declaredLength = Number(request.headers.get("Content-Length") || "0");
    if (declaredLength > limit)
      return Response.json(
        {
          error: {
            code: "request_too_large",
            message: "This upload is too large. Choose an image up to 2 MB.",
          },
        },
        { status: 413 },
      );
    let body: ArrayBuffer | undefined;
    if (!["GET", "HEAD"].includes(request.method) && request.body) {
      const reader = request.body.getReader();
      const chunks: Uint8Array[] = [];
      let length = 0;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        length += value.byteLength;
        if (length > limit) {
          await reader.cancel();
          return Response.json(
            {
              error: {
                code: "request_too_large",
                message:
                  "This request is too large. Logo images must be 2 MB or smaller.",
              },
            },
            { status: 413 },
          );
        }
        chunks.push(value);
      }
      const bytes = new Uint8Array(length);
      let offset = 0;
      for (const chunk of chunks) {
        bytes.set(chunk, offset);
        offset += chunk.byteLength;
      }
      body = bytes.buffer;
    }
    const response = await fetch(url, {
      method: request.method,
      headers,
      body,
      cache: "no-store",
      redirect: "manual",
      signal: AbortSignal.any([request.signal, AbortSignal.timeout(live ? 325000 : 30000)]),
    });
    const output = new Headers({
      "Cache-Control": "no-store",
      "Content-Type":
        response.headers.get("Content-Type") || "application/json",
    });
    if (live) {
      output.set("Cache-Control", "no-store, no-transform");
      output.set("X-Accel-Buffering", "no");
    }
    if (publicLogo) {
      output.set(
        "Cache-Control",
        response.headers.get("Cache-Control") || "no-store",
      );
      output.set("X-Content-Type-Options", "nosniff");
      output.set("Content-Security-Policy", "default-src 'none'; sandbox");
    }
    for (const name of ["Content-Disposition", "Retry-After", "X-Request-Id"]) {
      const value = response.headers.get(name);
      if (value) output.set(name, value);
    }
    // A guest proof may complete through an authenticated invitation review too.
    // Keep any newly issued Accounts tokens in the server session in that case.
    if (response.ok && path[0] === "invites" && path[2] === "accept") {
      const result = await response.json();
      if (result.tokens) {
        await createSession(result.tokens);
        delete result.tokens;
        result.switch_account_required = false;
      }
      return Response.json(result, {
        status: response.status,
        headers: output,
      });
    }
    return new Response(response.body, {
      status: response.status,
      headers: output,
    });
  } catch {
    return Response.json(
      {
        error: {
          code: "service_unavailable",
          message: "Silicon Organizations is temporarily unavailable.",
          hint: "Retry in a moment. Your sign-in has been kept.",
        },
      },
      { status: 503 },
    );
  }
}
export {
  proxy as GET,
  proxy as POST,
  proxy as PATCH,
  proxy as PUT,
  proxy as DELETE,
};
