import { apiOrigin, sameOrigin } from "@/lib/server/config";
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
      apiOrigin(),
    );
    url.search = new URL(request.url).search;
    const body = ["GET", "HEAD"].includes(request.method)
      ? undefined
      : await request.arrayBuffer();
    if (body && body.byteLength > 1024 * 1024)
      return Response.json(
        { error: { message: "This request is too large." } },
        { status: 413 },
      );
    const response = await fetch(url, {
      method: request.method,
      headers,
      body,
      cache: "no-store",
      redirect: "manual",
      signal: AbortSignal.timeout(30000),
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
