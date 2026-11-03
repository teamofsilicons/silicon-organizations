/** Only an explicit terminal credential result ends a durable browser session. */
export function refreshFailureIsFinal(body: unknown): boolean {
  if (!body || typeof body !== "object") return false;
  const error = (body as { error?: unknown }).error;
  const code =
    typeof error === "string"
      ? error
      : error && typeof error === "object"
        ? (error as { code?: unknown }).code
        : null;
  return (
    typeof code === "string" &&
    [
      "invalid_grant",
      "refresh_token_revoked",
      "refresh_token_expired",
      "account_deleted",
      "account_not_active",
      "org_app_not_allowed",
    ].includes(code)
  );
}
/** Refresh never extends the session horizon, even when a downstream answer claims a later date. */
export function refreshDeadline(
  original: number | undefined,
  returned: string | null | undefined,
): number | undefined {
  const parsed = returned ? Date.parse(returned) : NaN;
  if (!Number.isFinite(parsed)) return original;
  return original === undefined ? parsed : Math.min(original, parsed);
}
