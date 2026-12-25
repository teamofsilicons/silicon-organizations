const names: Record<string, string> = {
  "account.signin": "Signed in",
  "account.work_created": "Work account created",
  "id.changed": "Work ID changed",
  "oauth.token_revoked": "App token revoked",
  "org.publishing_policy_updated": "Publishing policy updated",
  "policy.member_changed": "Member app access changed",
  "policy.org_changed": "Organization app access changed",
  "policy.team_changed": "Team app access changed",
  "silicon.stk_rotated": "Silicon STK rotated",
  "team.added": "Added to a team",
  "team.removed": "Removed from a team",
};
/** An event kind in words: `invite.sent` becomes “Invite sent”. */
export function eventName(kind: string) {
  const words = kind.replace(/[._]/g, " ");
  return names[kind] ?? words.charAt(0).toUpperCase() + words.slice(1);
}
/** Runs of events that happened on the same local day, in the order they came. */
export function byDay<T extends { occurred_at: number }>(
  events: T[],
  now = new Date(),
) {
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  const days: { key: string; label: string; events: T[] }[] = [];
  for (const event of events) {
    const at = new Date(event.occurred_at * 1000);
    const key = at.toDateString();
    let day = days.at(-1);
    if (day?.key !== key) {
      day = {
        key,
        label:
          key === now.toDateString()
            ? "Today"
            : key === yesterday.toDateString()
              ? "Yesterday"
              : at.toLocaleDateString(undefined, { dateStyle: "long" }),
        events: [],
      };
      days.push(day);
    }
    day.events.push(event);
  }
  return days;
}
