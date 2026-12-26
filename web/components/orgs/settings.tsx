"use client";
import { useState } from "react";
import { PageBar } from "@teamofsilicons/silicon-ui/page-bar";
import { useToastStack } from "@teamofsilicons/silicon-ui/toast-stack";
import { useAction } from "@/lib/api";
import type { OrgDetail, TeamPermissions } from "@/lib/types";
import { LogoUpload, type LogoValue } from "./logo-upload";
import {
  Button,
  Checkbox,
  Input,
  Lead,
  Page,
  PolicyFields,
  Problem,
  Section,
  styles,
} from "./parts";

export function AccessSettings({ detail }: { detail: OrgDetail }) {
  const [settings, setSettings] = useState({ ...detail.org.settings });
  const { toast } = useToastStack();
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  return (
    <>
      <PageBar title="App access" />
      <Page>
        <Lead>
          Choose which apps your organization’s work accounts can sign into.
          Team and member grants are added, then every exclusion is applied.
        </Lead>
        <Section title="For everyone" box>
          <form
            className={styles.form}
            onSubmit={(event) => {
              event.preventDefault();
              void act
                .mutateAsync({
                  action: "policy_update",
                  scope: "org",
                  settings,
                })
                .then(() =>
                  toast({
                    type: "success",
                    title: "App access updated",
                    description:
                      "The new rules apply to sign-ins and existing sessions.",
                  }),
                )
                .catch(() => {});
            }}
          >
            <PolicyFields value={settings} onChange={setSettings} />
            <Problem error={act.error} />
            <Button type="submit" size="sm" loading={act.isPending}>
              Save app access
            </Button>
          </form>
        </Section>
      </Page>
    </>
  );
}

const permissionLabels: [Exclude<keyof TeamPermissions, "enabled">, string][] =
  [
    ["structure", "Create, rename and delete teams"],
    ["members", "Add members to teams and take them out"],
    ["admins", "Appoint and remove team admins"],
    ["settings", "Change team settings"],
  ];
export function GeneralSettings({ detail }: { detail: OrgDetail }) {
  return (
    <>
      <PageBar title="Settings" />
      <Page>
        <Identity detail={detail} />
        {detail.capabilities.owner ? (
          <AdminPermissions detail={detail} />
        ) : null}
      </Page>
    </>
  );
}
function Identity({ detail }: { detail: OrgDetail }) {
  const [name, setName] = useState(detail.org.name);
  const [logo, setLogo] = useState<LogoValue>({
    url: detail.org.logo_url ?? "",
  });
  const [uploading, setUploading] = useState(false);
  const [logoRevision, setLogoRevision] = useState(0);
  const { toast } = useToastStack();
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  return (
    <Section title="Identity" box>
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (uploading || act.isPending) return;
          void act
            .mutateAsync({
              action: "update",
              name,
              // Only a logo that changed: a server with an older address would take the link shown
              // here for somebody else's picture, and delete the upload.
              ...(logo.id
                ? { logo_id: logo.id }
                : logo.url !== (detail.org.logo_url ?? "")
                  ? { logo_url: logo.url || null }
                  : {}),
            })
            .then(() => {
              toast({ type: "success", title: "Settings saved" });
              setLogoRevision((revision) => revision + 1);
            })
            .catch(() => {});
        }}
      >
        <Input
          label="Organization name"
          value={name}
          onChange={(event) => setName(event.target.value)}
          required
          maxLength={100}
        />
        <Input
          label="Org ID"
          value={detail.org.org_id}
          readOnly
          description="The org ID is permanent and appears in every work account’s ID."
        />
        <LogoUpload
          key={logoRevision}
          value={logo}
          onChange={setLogo}
          onBusyChange={setUploading}
          disabled={act.isPending}
        />
        <Problem error={act.error} />
        <Button
          type="submit"
          size="sm"
          loading={act.isPending}
          disabled={uploading}
        >
          Save identity
        </Button>
      </form>
    </Section>
  );
}
function AdminPermissions({ detail }: { detail: OrgDetail }) {
  const [permissions, setPermissions] = useState({
    ...detail.org.admin_team_permissions,
  });
  const { toast } = useToastStack();
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  return (
    <Section title="Admin team permissions" box>
      <div className={styles.form}>
        <Checkbox
          label="Admins can manage teams"
          checked={permissions.enabled}
          onCheckedChange={(on) =>
            setPermissions({ ...permissions, enabled: on === true })
          }
          description="Owners can always manage teams. Team admins keep their own team’s permissions."
        />
        {permissionLabels.map(([key, label]) => (
          <Checkbox
            key={key}
            label={label}
            checked={permissions[key]}
            disabled={!permissions.enabled}
            onCheckedChange={(on) =>
              setPermissions({ ...permissions, [key]: on === true })
            }
          />
        ))}
        <Problem error={act.error} />
        <Button
          size="sm"
          variant="secondary"
          loading={act.isPending}
          onClick={() =>
            void act
              .mutateAsync({
                action: "update",
                admin_team_permissions: permissions,
              })
              .then(() =>
                toast({ type: "success", title: "Admin permissions saved" }),
              )
              .catch(() => {})
          }
        >
          Save admin permissions
        </Button>
      </div>
    </Section>
  );
}
