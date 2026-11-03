"use client";
import { useState } from "react";
import { useAction } from "@/lib/api";
import { LogoUpload, type LogoValue } from "./logo-upload";
import type { OrgDetail, TeamPermissions } from "@/lib/types";
import {
  Button,
  Card,
  Heading,
  Input,
  Checkbox,
  Problem,
  PolicyFields,
  Alert,
} from "./parts";
export function AccessSettings({ detail }: { detail: OrgDetail }) {
  const [settings, setSettings] = useState({ ...detail.org.settings });
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  const [saved, setSaved] = useState(false);
  return (
    <>
      <Heading
        title="App access"
        description="Choose which apps your organization’s work accounts can sign into. Team and member grants are added, then every exclusion is applied."
      />
      <Card>
        <form
          className="org-form"
          onSubmit={(event) => {
            event.preventDefault();
            setSaved(false);
            void act
              .mutateAsync({ action: "policy_update", scope: "org", settings })
              .then(() => setSaved(true))
              .catch(() => {});
          }}
        >
          <PolicyFields
            value={settings}
            onChange={(value) => {
              setSettings(value);
              setSaved(false);
            }}
          />
          <Problem error={act.error} />
          {saved ? (
            <Alert tone="success" title="App access updated">
              The new rules apply to sign-ins and existing sessions.
            </Alert>
          ) : null}
          <Button type="submit" loading={act.isPending}>
            Save app access
          </Button>
        </form>
      </Card>
    </>
  );
}
export function GeneralSettings({ detail }: { detail: OrgDetail }) {
  const [name, setName] = useState(detail.org.name);
  const [logo, setLogo] = useState<LogoValue>({
    url: detail.org.logo_url ?? "",
  });
  const [uploading, setUploading] = useState(false);
  const [logoRevision, setLogoRevision] = useState(0);
  const [permissions, setPermissions] = useState({
    ...detail.org.admin_team_permissions,
  });
  const [saved, setSaved] = useState(false);
  const act = useAction(`/orgs/${detail.org.org_id}/actions`);
  const labels: Record<Exclude<keyof TeamPermissions, "enabled">, string> = {
    structure: "Create, rename and delete teams",
    members: "Add members to teams and take them out",
    admins: "Appoint and remove team admins",
    settings: "Change team settings",
  };
  return (
    <>
      <Heading
        title="Organization settings"
        description="Keep your organization’s identity and admin permissions up to date."
      />
      <Card title="Identity">
        <form
          className="org-form"
          onSubmit={(event) => {
            event.preventDefault();
            setSaved(false);
            if (uploading || act.isPending) return;
            void act
              .mutateAsync({
                action: "update",
                name,
                ...(logo.id
                  ? { logo_id: logo.id }
                  : { logo_url: logo.url || null }),
              })
              .then(() => {
                setSaved(true);
                setLogoRevision((revision) => revision + 1);
              })
              .catch(() => {});
          }}
        >
          <Input
            label="Org ID"
            value={detail.org.org_id}
            readOnly
            description="The org ID is permanent and appears in every work account’s ID."
          />
          <Input
            label="Organization name"
            value={name}
            onChange={(event) => {
              setName(event.target.value);
              setSaved(false);
            }}
            required
            maxLength={100}
          />
          <LogoUpload
            key={logoRevision}
            value={logo}
            onChange={(value) => {
              setLogo(value);
              setSaved(false);
            }}
            onBusyChange={(busy) => {
              setUploading(busy);
              if (busy) setSaved(false);
            }}
            disabled={act.isPending}
          />
          <Problem error={act.error} />
          {saved ? <Alert tone="success" title="Settings saved" /> : null}
          <Button type="submit" loading={act.isPending} disabled={uploading}>
            Save identity
          </Button>
        </form>
      </Card>
      {detail.capabilities.owner ? (
        <Card title="Admin team permissions">
          <div className="org-form">
            <Checkbox
              label="Admins can manage teams"
              checked={permissions.enabled}
              onCheckedChange={(on) =>
                setPermissions({ ...permissions, enabled: on === true })
              }
              description="Owners can always manage teams. Team admins keep their own team’s permissions."
            />
            {Object.entries(labels).map(([key, label]) => (
              <Checkbox
                key={key}
                label={label}
                checked={permissions[key as keyof TeamPermissions]}
                disabled={!permissions.enabled}
                onCheckedChange={(on) =>
                  setPermissions({ ...permissions, [key]: on === true })
                }
              />
            ))}
            <Button
              variant="secondary"
              loading={act.isPending}
              onClick={() =>
                void act
                  .mutateAsync({
                    action: "update",
                    admin_team_permissions: permissions,
                  })
                  .catch(() => {})
              }
            >
              Save admin permissions
            </Button>
          </div>
        </Card>
      ) : null}
    </>
  );
}
