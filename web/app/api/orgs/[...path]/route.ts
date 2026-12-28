import { sameOrigin } from "@/lib/server/config";
import { organizationsBackend } from "@/lib/server/endpoints";
import { accessToken, createSession } from "@/lib/server/session";
type Context = { params: Promise<{ path: string[] }> };
async function proxy(request: Request, context: Context) {
  const { path } = await context.params;
  if (
    path.some(
      (segment) =>
        segment === "." ||
        segment === ".." ||
        !/^[a-zA-Z0-9_.-]+$/.test(segment),
    ) ||
    ["internal", "auth", "dev"].includes(path[0] ?? "") ||
    // Pages open live updates on the backend itself.
    (request.method === "GET" && path[0] === "orgs" && path[2] === "events")
  )
    return Response.json(
      { error: { message: "This endpoint is unavailable in the browser." } },
      { status: 404 },
    );
  // The backend serves logos now. Other apps may have saved a link to one from before.
  if (request.method === "GET" && path[0] === "logos" && path.length === 2)
    return Response.redirect(
      new URL(`/v1/logos/${path[1]}`, organizationsBackend()),
      307,
    );
  if (!["GET", "HEAD"].includes(request.method) && !sameOrigin(request))
    return Response.json(
      {
        error: { message: "This action must come from Silicon Organizations." },
      },
      { status: 403 },
    );
  try {
    const token = await accessToken();
    const publicRead =
      request.method === "GET" &&
      (path[0] === "meta" ||
        (path[0] === "invites" && path.length === 2) ||
        (path[0] === "orgs" && path[1] === "availability"));
    if (!token && !publicRead)
      return Response.json(
        { error: { code: "unauthenticated", message: "Sign in to continue." } },
        { status: 401 },
      );
    const headers = new Headers({ Accept: "application/json" });
    if (token) headers.set("Authorization", `Bearer ${token}`);
    const key = request.headers.get("Idempotency-Key");
    if (key) headers.set("Idempotency-Key", key);
    if (request.headers.has("Content-Type"))
      headers.set("Content-Type", request.headers.get("Content-Type")!);
    const url = new URL(
      `/v1/${path.map(encodeURIComponent).join("/")}`,
      organizationsBackend(),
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
      signal: AbortSignal.any([request.signal, AbortSignal.timeout(30000)]),
    });
    const output = new Headers({
      "Cache-Control": "no-store",
      "Content-Type":
        response.headers.get("Content-Type") || "application/json",
    });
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
