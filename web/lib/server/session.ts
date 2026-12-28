import {
  createCipheriv,
  createDecipheriv,
  randomBytes,
  randomUUID,
} from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { cookies } from "next/headers";
import {
  accountsBackend,
  organizationsBackend,
  organizationsPages,
} from "./endpoints";
import { refreshDeadline, refreshFailureIsFinal } from "./refresh-policy";
import { sessionDirectory, sessionStore } from "./session-store";

const secure = () => organizationsPages().startsWith("https:");
// The prefix prevents another subdomain from injecting a Domain cookie on HTTPS deployments.
export const SESSION_COOKIE = secure() ? "__Host-so_session" : "so_session";
export const FLOW_COOKIE = secure() ? "__Host-so_signin" : "so_signin";
const SESSION_AGE = 900 * 24 * 3600;
type TokenResponse = {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  refresh_token_expires_at?: string | null;
};
type Session = TokenResponse & {
  id: string;
  issued_by: string;
  expires_at: number;
  refresh_expires_at: number;
  refresh_key?: string;
};
/** What a signed-out session leaves behind, so that an answer still on its way cannot bring it back. */
type Ended = { id: string; ended: true };
/** Tokens go only to the services that issued them: after either address changes, people sign in again. */
const issuer = () => `${organizationsBackend()} ${accountsBackend()}`;
let keyPromise: Promise<Buffer> | undefined;
async function sessionKey(): Promise<Buffer> {
  if (!keyPromise)
    keyPromise = (async () => {
      const env = process.env.ORGANIZATIONS_SESSION_KEY;
      if (env) {
        const key = Buffer.from(env, "base64url");
        if (key.length !== 32)
          throw new Error(
            "ORGANIZATIONS_SESSION_KEY must encode exactly 32 bytes.",
          );
        return key;
      }
      if (process.env.NODE_ENV === "production")
        throw new Error(
          "Set ORGANIZATIONS_SESSION_KEY before starting production.",
        );
      await mkdir(sessionDirectory(), { recursive: true, mode: 0o700 });
      const path = join(sessionDirectory(), "key");
      try {
        await writeFile(path, randomBytes(32), { mode: 0o600, flag: "wx" });
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
      }
      return readFile(path);
    })();
  return keyPromise;
}
export async function seal(value: unknown): Promise<string> {
  const iv = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", await sessionKey(), iv);
  const body = Buffer.concat([
    cipher.update(JSON.stringify(value), "utf8"),
    cipher.final(),
  ]);
  return Buffer.concat([iv, cipher.getAuthTag(), body]).toString("base64url");
}
export async function unseal<T>(value: string): Promise<T | null> {
  try {
    const bytes = Buffer.from(value, "base64url");
    if (bytes.length < 29) return null;
    const cipher = createDecipheriv(
      "aes-256-gcm",
      await sessionKey(),
      bytes.subarray(0, 12),
    );
    cipher.setAuthTag(bytes.subarray(12, 28));
    return JSON.parse(
      Buffer.concat([
        cipher.update(bytes.subarray(28)),
        cipher.final(),
      ]).toString("utf8"),
    ) as T;
  } catch {
    return null;
  }
}
export const cookieOptions = () => ({
  httpOnly: true,
  secure: secure(),
  sameSite: "lax" as const,
  path: "/",
});
export async function sessionId(): Promise<string | null> {
  const value = (await cookies()).get(SESSION_COOKIE)?.value;
  const data = value
    ? await unseal<{ id: string; expires: number }>(value)
    : null;
  return data && /^[a-f0-9]{64}$/.test(data.id) && data.expires > Date.now()
    ? data.id
    : null;
}
/** Keeps the tokens on the server and returns the sealed cookie that finds them. */
export async function startSession(
  tokens: TokenResponse,
): Promise<{ cookie: string; expires: number }> {
  if (
    !tokens.access_token ||
    !tokens.refresh_token ||
    !Number.isFinite(tokens.expires_in) ||
    tokens.expires_in <= 0
  )
    throw new Error(
      "The authentication service returned an incomplete session.",
    );
  const expires = tokens.refresh_token_expires_at
    ? Date.parse(tokens.refresh_token_expires_at)
    : Date.now() + SESSION_AGE * 1000;
  if (!Number.isFinite(expires) || expires <= Date.now())
    throw new Error("The authentication service returned an expired session.");
  const id = randomBytes(32).toString("hex");
  const session: Session = {
    ...tokens,
    id,
    issued_by: issuer(),
    expires_at: Date.now() + tokens.expires_in * 1000,
    refresh_expires_at: expires,
  };
  const store = await sessionStore();
  if (!(await store.write(id, null, await seal(session), expires)))
    throw new Error("The session could not be saved.");
  return { cookie: await seal({ id, expires }), expires };
}
export async function createSession(tokens: TokenResponse): Promise<void> {
  const { cookie, expires } = await startSession(tokens);
  (await cookies()).set(SESSION_COOKIE, cookie, {
    ...cookieOptions(),
    maxAge: Math.floor((expires - Date.now()) / 1000),
  });
}
async function read(id: string) {
  const row = await (await sessionStore()).read(id);
  const value = row && (await unseal<Session | Ended>(row.payload));
  return value?.id === id ? { version: row!.version, value } : null;
}
export async function accessToken(): Promise<string | null> {
  const id = await sessionId();
  return id && accessTokenFor(id);
}
/** Any number of servers may do this at once: each change replaces only the version it read. */
export async function accessTokenFor(id: string): Promise<string | null> {
  const store = await sessionStore();
  for (let attempt = 0; attempt < 12; attempt++) {
    const entry = await read(id);
    if (!entry || "ended" in entry.value) return null;
    const { version, value: session } = entry;
    if (
      session.issued_by !== issuer() ||
      session.refresh_expires_at <= Date.now()
    )
      return null;
    if (session.expires_at > Date.now() + 30000) return session.access_token;
    const replace = async (next: Session | Ended, expires: number) =>
      store.write(id, version, await seal(next), expires);
    if (!session.refresh_key) {
      // Saved before the exchange, so a retry or another server repeats this refresh instead of starting a second.
      await replace(
        { ...session, refresh_key: randomUUID() },
        session.refresh_expires_at,
      );
      continue;
    }
    const response = await fetch(`${organizationsBackend()}/v1/auth/refresh`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "Idempotency-Key": session.refresh_key,
      },
      body: JSON.stringify({ refresh_token: session.refresh_token }),
      cache: "no-store",
      signal: AbortSignal.timeout(15000),
    });
    if (!response.ok) {
      const failure = await response.json().catch(() => null);
      if (!refreshFailureIsFinal(failure))
        throw new Error("Your session could not be refreshed. Please retry.");
      if (await replace({ id, ended: true }, session.refresh_expires_at))
        return null;
      continue;
    }
    const tokens = (await response.json()) as TokenResponse;
    if (
      !tokens.access_token ||
      !tokens.refresh_token ||
      !Number.isFinite(tokens.expires_in) ||
      tokens.expires_in <= 0
    )
      throw new Error(
        "The authentication service returned an incomplete refresh.",
      );
    const expires = refreshDeadline(
      session.refresh_expires_at,
      tokens.refresh_token_expires_at,
    )!;
    const next: Session = {
      ...tokens,
      id,
      issued_by: session.issued_by,
      expires_at: Date.now() + tokens.expires_in * 1000,
      refresh_expires_at: expires,
    };
    if (await replace(next, expires)) return tokens.access_token;
  }
  throw new Error("Your session is busy. Please retry.");
}
export async function endSession(id: string): Promise<void> {
  const store = await sessionStore();
  for (let attempt = 0; attempt < 12; attempt++) {
    const entry = await read(id);
    if (!entry || "ended" in entry.value) return;
    const ended = await seal({ id, ended: true });
    const until = entry.value.refresh_expires_at;
    if (await store.write(id, entry.version, ended, until)) return;
  }
  throw new Error("Sign-out could not be saved. Please retry.");
}
export async function revokeSession(): Promise<void> {
  const id = await sessionId();
  if (id) await endSession(id);
  (await cookies()).delete(SESSION_COOKIE);
}
export async function clearFlow(): Promise<void> {
  (await cookies()).delete(FLOW_COOKIE);
}
