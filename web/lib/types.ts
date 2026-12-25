export interface Account {
  uuid: string;
  id: string | null;
  kind: "carbon" | "silicon";
  display_name: string;
  pfp_url?: string | null;
  timezone?: string;
  org?: { org_id: string; name: string; logo_url?: string | null } | null;
  org_id?: string | null;
}
export interface Settings {
  mode: "everywhere" | "only" | "except";
  apps: string[];
  extra_apps: string[];
  excluded_apps: string[];
}
export const emptySettings: Settings = {
  mode: "everywhere",
  apps: [],
  extra_apps: [],
  excluded_apps: [],
};
export interface TeamPermissions {
  enabled: boolean;
  structure: boolean;
  members: boolean;
  admins: boolean;
  settings: boolean;
}
export interface Organization {
  org_id: string;
  name: string;
  logo_url: string | null;
  created_at: number;
  version: number;
  settings: Settings;
  admin_team_permissions: TeamPermissions;
}
export interface Member extends Account {
  org_id: string;
  owner: boolean;
  admin: boolean;
  effective_admin?: boolean;
  manage_admins: boolean;
  settings: Settings;
  joined_at: number;
  removed_at?: number | null;
}
export function memberIsAdmin(member: Member, teams: Team[]): boolean {
  return (
    member.owner ||
    member.admin ||
    member.effective_admin === true ||
    teams.some((team) => team.admin_team && team.members.includes(member.uuid))
  );
}
export interface Team {
  id: string;
  name: string;
  description: string | null;
  members: string[];
  admins: string[];
  admin_team: boolean;
  settings: Settings;
}
export interface Invite {
  id: string;
  org_id?: string;
  org_name?: string;
  target: string;
  target_uuid?: string | null;
  handle: string;
  teams: string[];
  team_admins: string[];
  admin: boolean;
  manage_admins: boolean;
  settings: Settings;
  invited_by: string;
  created_at: number;
  expires_at: number;
  status: string;
  acceptance_url?: string;
}
export interface OwnerOffer {
  id: string;
  member: string;
  offered_by: string;
  created_at: number;
  status: string;
}
export interface Vote {
  id: string;
  target: string;
  started_by: string;
  also_remove: boolean;
  electorate: string[];
  ballots: Record<string, boolean>;
  created_at: number;
  expires_at: number;
  status: string;
}
export interface Capabilities {
  owner: boolean;
  admin: boolean;
  manage_admins: boolean;
  team_admins: string[];
  team_structure: boolean;
  team_members: boolean;
  team_admins_manage: boolean;
  team_settings: boolean;
}
export interface OrgDetail {
  org: Organization;
  members: Member[];
  teams: Team[];
  invites: Invite[];
  owner_offers: OwnerOffer[];
  votes: Vote[];
  capabilities: Capabilities;
}
export type OrgSummary = Pick<Organization, "org_id" | "name" | "logo_url"> & {
  work_account?: Account;
  owner?: boolean;
  admin?: boolean;
};
export interface Me {
  account: Account;
  organizations: OrgSummary[];
  invites: Pick<Invite, "id" | "org_id" | "org_name" | "handle">[];
}
export interface LogEntry {
  id: number;
  kind: string;
  actor: string;
  member: string | null;
  team?: string | null;
  app: string | null;
  occurred_at: number;
  data: Record<string, unknown>;
}
export const orgOf = (account: Account | undefined) =>
  account?.org?.org_id ?? account?.org_id ?? account?.id?.split(".")[1] ?? null;
