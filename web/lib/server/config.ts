export const appId = "silicon-organizations";
export const apiOrigin = () =>
  process.env.ORGANIZATIONS_API_URL || "http://127.0.0.1:8660";
export const publicOrigin = () =>
  process.env.ORGANIZATIONS_PUBLIC_URL ||
  (process.env.NODE_ENV === "production"
    ? "https://organizations.teamofsilicons.com"
    : "http://localhost:8661");
export const accountsOrigin = () =>
  process.env.ACCOUNTS_PUBLIC_URL ||
  (process.env.NODE_ENV === "production"
    ? "https://accounts.teamofsilicons.com"
    : "http://localhost:8650");
export function safeReturn(value: string | null): string {
  if (
    !value?.startsWith("/") ||
    value.startsWith("//") ||
    value.includes("\\") ||
    Array.from(value).some(
      (character) =>
        character.charCodeAt(0) < 32 || character.charCodeAt(0) === 127,
    )
  )
    return "/";
  try {
    const target = new URL(value, "https://return.invalid");
    return target.origin === "https://return.invalid" ? value : "/";
  } catch {
    return "/";
  }
}
export function sameOrigin(request: Request): boolean {
  return request.headers.get("origin") === publicOrigin();
}
