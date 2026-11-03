import {
  createCipheriv,
  createDecipheriv,
  randomBytes,
  randomUUID,
} from "node:crypto";
import { mkdir, readFile, rename, writeFile, unlink } from "node:fs/promises";
import { join } from "node:path";
import { cookies } from "next/headers";
import lockfile from "proper-lockfile";
import { refreshDeadline, refreshFailureIsFinal } from "./refresh-policy";
import { apiOrigin, publicOrigin } from "./config";

// The prefix prevents another subdomain from injecting a Domain cookie on HTTPS deployments.
export const SESSION_COOKIE = publicOrigin().startsWith("https:")
  ? "__Host-so_session"
  : "so_session";
export const FLOW_COOKIE = publicOrigin().startsWith("https:")
  ? "__Host-so_signin"
  : "so_signin";
const SESSION_AGE = 900 * 24 * 3600;
type TokenResponse = {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  refresh_token_expires_at?: string | null;
};
type Session = TokenResponse & {
  expires_at: number;
  refresh_key?: string;
  refresh_expires_at?: number;
  revoked?: boolean;
};
const directory = () =>
  process.env.ORGANIZATIONS_SESSION_DIR || join(process.cwd(), ".sessions");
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
      await mkdir(directory(), { recursive: true, mode: 0o700 });
      const path = join(directory(), "key");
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
  secure: publicOrigin().startsWith("https:"),
  sameSite: "lax" as const,
  path: "/",
});
async function save(id: string, session: Session): Promise<void> {
  await mkdir(directory(), { recursive: true, mode: 0o700 });
  const file = join(directory(), `${id}.json`),
    temporary = `${file}.${randomUUID()}`;
  await writeFile(temporary, await seal(session), { mode: 0o600 });
  await rename(temporary, file);
}
async function read(id: string): Promise<Session | null> {
  try {
    return await unseal<Session>(
      await readFile(join(directory(), `${id}.json`), "utf8"),
    );
  } catch {
    return null;
  }
}
export async function sessionId(): Promise<string | null> {
  const value = (await cookies()).get(SESSION_COOKIE)?.value;
  const data = value
    ? await unseal<{ id: string; expires: number }>(value)
    : null;
  return data && /^[a-f0-9]{64}$/.test(data.id) && data.expires > Date.now()
    ? data.id
    : null;
}
export async function createSession(tokens: TokenResponse): Promise<void> {
  if (
    !tokens.access_token ||
    !tokens.refresh_token ||
    !Number.isFinite(tokens.expires_in) ||
    tokens.expires_in <= 0
  )
    throw new Error(
      "The authentication service returned an incomplete session.",
    );
  const id = randomBytes(32).toString("hex");
  const refreshExpires = tokens.refresh_token_expires_at
    ? Date.parse(tokens.refresh_token_expires_at)
    : Date.now() + SESSION_AGE * 1000;
  if (!Number.isFinite(refreshExpires) || refreshExpires <= Date.now())
    throw new Error("The authentication service returned an expired session.");
  await save(id, {
    ...tokens,
    expires_at: Date.now() + tokens.expires_in * 1000,
    refresh_expires_at: refreshExpires,
  });
  (await cookies()).set(
    SESSION_COOKIE,
    await seal({ id, expires: refreshExpires }),
    {
      ...cookieOptions(),
      maxAge: Math.floor((refreshExpires - Date.now()) / 1000),
    },
  );
}
const locks = new Map<string, Promise<unknown>>();
async function locked<T>(id: string, action: () => Promise<T>): Promise<T> {
  const prior = locks.get(id) ?? Promise.resolve();
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const tail = prior.catch(() => {}).then(() => gate);
  locks.set(id, tail);
  await prior.catch(() => {});
  // A heartbeat lease recovers after a killed process; a live holder renews every five seconds.
  // The operation key is saved before exchange, so recovery replays the same refresh operation.
  let compromised: Error | null = null;
  try {
    const release = await lockfile.lock(join(directory(), `${id}.json`), {
      realpath: false,
      stale: 30000,
      update: 5000,
      retries: { retries: 40, factor: 1, minTimeout: 100, maxTimeout: 100 },
      onCompromised: (error) => {
        compromised = error;
      },
    });
    try {
      const result = await action();
      if (compromised) throw compromised;
      return result;
    } finally {
      await release().catch(() => {});
    }
  } finally {
    release();
    if (locks.get(id) === tail) locks.delete(id);
  }
}
export async function accessToken(
  forceRefresh = false,
): Promise<string | null> {
  const id = await sessionId();
  if (!id) return null;
  return locked(id, async () => {
    const session = await read(id);
    if (
      !session ||
      session.revoked ||
      (session.refresh_expires_at !== undefined &&
        session.refresh_expires_at <= Date.now())
    )
      return null;
    if (!forceRefresh && session.expires_at > Date.now() + 30000)
      return session.access_token;
    session.refresh_key ||= randomUUID();
    await save(id, session);
    const response = await fetch(`${apiOrigin()}/v1/auth/refresh`, {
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
      if (refreshFailureIsFinal(failure)) {
        await save(id, { ...session, revoked: true });
        return null;
      }
      throw new Error("Your session could not be refreshed. Please retry.");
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
    await save(id, {
      ...tokens,
      expires_at: Date.now() + tokens.expires_in * 1000,
      refresh_expires_at: refreshDeadline(
        session.refresh_expires_at,
        tokens.refresh_token_expires_at,
      ),
    });
    return tokens.access_token;
  });
}
export async function revokeSession(): Promise<void> {
  const id = await sessionId();
  if (id)
    await locked(id, async () => {
      const session = await read(id);
      if (session) await save(id, { ...session, revoked: true });
    });
  (await cookies()).delete(SESSION_COOKIE);
}
export async function clearFlow(): Promise<void> {
  (await cookies()).delete(FLOW_COOKIE);
}
export async function removeSessionFile(id: string): Promise<void> {
  if (/^[a-f0-9]{64}$/.test(id))
    await unlink(join(directory(), `${id}.json`)).catch(() => {});
}
