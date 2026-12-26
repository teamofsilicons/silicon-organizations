import { organizationsPages } from "./endpoints";

export const appId = "silicon-organizations";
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
  return request.headers.get("origin") === organizationsPages();
}
