"use client";
import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowRight } from "lucide-react";
import { useAction } from "@/lib/api";
import { usePerson, type Person } from "@/lib/people";
import { emptySettings, type OrgDetail, type Settings } from "@/lib/types";
import { flow, SavedOnce, Steps } from "./flow";
import {
  Button,
  Checkbox,
  Input,
  PolicyFields,
  Problem,
  styles,
  TeamPicker,
} from "./parts";
import { PeoplePicker, PersonLabel } from "./people";

function suggestHandle(value: string) {
  return value
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9_-]/g, "_")
    .slice(0, 30);
}
/** Inviting a Carbon or creating a Silicon, in three steps. */
export function AddMember({
  kind,
  detail,
  insist,
  onCancel,
  onBusy,
  onDone,
}: {
  kind: "carbon" | "silicon";
  detail: OrgDetail;
  /** The person tried to close the window while it must stay open. */
  insist: boolean;
  onCancel: () => void;
  onBusy: (busy: boolean) => void;
  onDone: (message: string) => void;
}) {
  const caps = detail.capabilities;
  const eligible = detail.teams.filter(
    (team) =>
      (caps.team_members || caps.team_admins.includes(team.id)) &&
      (!team.admin_team || caps.manage_admins),
  );
  const teamRequired = !caps.admin && !caps.owner;
  const [step, setStep] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const previousStep = useRef(step);
  useEffect(() => {
    if (previousStep.current !== step) {
      previousStep.current = step;
      heading.current?.focus({ preventScroll: true });
      content.current?.scrollTo({ top: 0 });
      heading.current?.closest('[role="dialog"]')?.scrollTo({ top: 0 });
    }
  }, [step]);
  const [target, setTarget] = useState("");
  const [picked, setPicked] = useState<Person | null>(null);
  const exact = usePerson(target, !picked);
  const recipient =
    picked ??
    (exact.person?.kind === "carbon" && !exact.person.id.includes(".")
      ? exact.person
      : undefined);
  const [handle, setHandle] = useState("");
  const [handleDirty, setHandleDirty] = useState(false);
  const [name, setName] = useState("");
  const [teams, setTeams] = useState<string[]>(() =>
    teamRequired && eligible.length === 1 ? [eligible[0]!.id] : [],
  );
  const [teamAdmins, setTeamAdmins] = useState<string[]>([]);
  const [admin, setAdmin] = useState(false);
  const [manageAdmins, setManageAdmins] = useState(false);
  const [settings, setSettings] = useState<Settings>({ ...emptySettings });
  const [stk, setStk] = useState<string | null>(null);
  const [advanced, setAdvanced] = useState(false);
  const action = useAction<{
    stk?: string;
    account?: { stk?: string };
    acceptance_url?: string;
  }>(`/orgs/${detail.org.org_id}/actions`);
  const names = (ids: string[]) =>
    eligible
      .filter((team) => ids.includes(team.id))
      .map((team) => team.name)
      .join(", ");
  if (stk)
    return (
      <SavedOnce
        stk={stk}
        title="Save this STK now"
        insist={insist}
        onSaved={() => {
          setStk(null);
          onDone("Silicon created");
        }}
      >
        Copy it and give it to the Silicon securely. It will not be shown again.
      </SavedOnce>
    );
  const adminTeams = eligible.filter(
    (team) =>
      teams.includes(team.id) &&
      (caps.team_admins_manage || caps.team_admins.includes(team.id)),
  );
  return (
    <form
      className={flow.flow}
      onSubmit={(event) => {
        event.preventDefault();
        if (step < 2) {
          if (step === 1 && teamRequired && !teams.length) return;
          setStep(step + 1);
          return;
        }
        onBusy(true);
        void action
          .mutateAsync({
            action: kind === "carbon" ? "invite" : "silicon_create",
            ...(kind === "carbon"
              ? {
                  target,
                  ...(recipient && !target.includes("@")
                    ? { target_uuid: recipient.uuid }
                    : {}),
                }
              : { display_name: name }),
            handle,
            teams,
            team_admins: teamAdmins,
            admin,
            manage_admins: manageAdmins,
            settings,
          })
          .then((result) => {
            const secret = result.stk ?? result.account?.stk;
            action.reset();
            if (secret) setStk(secret);
            else
              onDone(kind === "carbon" ? "Invitation sent" : "Silicon created");
          })
          .catch(() => onBusy(false));
      }}
    >
      <div className={flow.content} ref={content}>
        <Steps steps={["Details", "Teams & access", "Review"]} current={step} />
        <div className={flow.intro}>
          <h3 ref={heading} tabIndex={-1}>
            {
              [
                "Start with the basics",
                "Choose teams and access",
                "Review before you finish",
              ][step]
            }
          </h3>
          <p>
            {step === 0
              ? kind === "carbon"
                ? "Who would you like to invite? They’ll use a separate work account in this organization."
                : "Give this Silicon a name and its own work identity."
              : step === 1
                ? teamRequired
                  ? "Choose at least one team you manage."
                  : "These are optional and can be changed later."
                : kind === "carbon"
                  ? "The invitation will be emailed and stays open for two weeks."
                  : "The organization will be its custodian. You’ll receive its STK once, after creation."}
          </p>
        </div>
        {step === 0 ? (
          <>
            {kind === "carbon" ? (
              <PeoplePicker
                kind="carbon"
                personal
                allowEmail
                selected={picked}
                id="add-member-identity"
                label="Email or c:id"
                value={target}
                onChange={(next, person) => {
                  setPicked(person ?? null);
                  setTarget(next);
                  if (!handleDirty)
                    setHandle(
                      suggestHandle(next.replace(/^c:/i, "").split("@")[0]!),
                    );
                }}
                required
                placeholder="name@company.com or c:handle"
              />
            ) : (
              <Input
                id="add-member-identity"
                label="Display name"
                value={name}
                onChange={(event) => {
                  const next = event.target.value;
                  setName(next);
                  if (!handleDirty) setHandle(suggestHandle(next));
                }}
                required
                maxLength={100}
              />
            )}
            <Input
              label="Work handle"
              prefix={kind === "carbon" ? "c:" : "si:"}
              suffix={`.${detail.org.org_id}`}
              value={handle}
              onChange={(event) => {
                setHandleDirty(true);
                setHandle(event.target.value.toLowerCase());
              }}
              pattern="[a-z0-9_-]{3,30}"
              minLength={3}
              maxLength={30}
              required
              autoCapitalize="none"
              spellCheck={false}
              description="3–30 letters, numbers, hyphens or underscores."
            />
          </>
        ) : null}
        {step === 1 ? (
          <>
            <TeamPicker
              teams={eligible}
              value={teams}
              onChange={(next) => {
                setTeams(next);
                setTeamAdmins(teamAdmins.filter((id) => next.includes(id)));
              }}
            />
            {adminTeams.length ? (
              <TeamPicker
                label="Team admin in"
                teams={adminTeams}
                value={teamAdmins}
                onChange={setTeamAdmins}
              />
            ) : null}
            {caps.manage_admins || caps.owner ? (
              <Checkbox
                label="Org admin"
                description="Can manage members, app access and settings."
                checked={admin}
                onCheckedChange={(on) => {
                  setAdmin(on === true);
                  if (!on) setManageAdmins(false);
                }}
              />
            ) : null}
            {caps.owner && admin ? (
              <Checkbox
                label="Manage admins"
                description="Can appoint and remove other admins. Only owners can remove this permission."
                checked={manageAdmins}
                onCheckedChange={(on) => setManageAdmins(on === true)}
              />
            ) : null}
            {caps.admin || caps.owner ? (
              <div>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-expanded={advanced}
                  onClick={() => setAdvanced(!advanced)}
                >
                  {`${advanced ? "Hide" : "Set"} member app access`}
                </Button>
              </div>
            ) : null}
            {advanced ? (
              <PolicyFields
                value={settings}
                onChange={setSettings}
                scope="member"
              />
            ) : null}
          </>
        ) : null}
        {step === 2 ? (
          <dl className={flow.review}>
            <div>
              <dt>{kind === "carbon" ? "Invite" : "Name"}</dt>
              <dd>
                {kind === "carbon" && recipient ? (
                  <PersonLabel person={recipient} />
                ) : kind === "carbon" ? (
                  target
                ) : (
                  name
                )}
                {recipient && target.includes("@") ? <div>{target}</div> : null}
              </dd>
            </div>
            <div>
              <dt>Work account</dt>
              <dd>
                {kind === "carbon" ? "c" : "si"}:{handle}.{detail.org.org_id}
              </dd>
            </div>
            <div>
              <dt>Teams</dt>
              <dd>{names(teams) || "None yet"}</dd>
            </div>
            <div>
              <dt>Role</dt>
              <dd>
                {admin
                  ? manageAdmins
                    ? "Org admin · Can manage admins"
                    : "Org admin"
                  : "Member"}
                {teamAdmins.length ? ` · Team admin: ${names(teamAdmins)}` : ""}
              </dd>
            </div>
            {settings.extra_apps.length || settings.excluded_apps.length ? (
              <div>
                <dt>Member app access</dt>
                <dd>
                  {[
                    settings.extra_apps.length
                      ? `Extra: ${settings.extra_apps.join(", ")}`
                      : "",
                    settings.excluded_apps.length
                      ? `Excluded: ${settings.excluded_apps.join(", ")}`
                      : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </dd>
              </div>
            ) : null}
          </dl>
        ) : null}
        <Problem error={action.error} />
        {insist && action.isPending ? (
          <p role="status" className={styles.help}>
            Please wait for this action to finish before closing.
          </p>
        ) : null}
      </div>
      <div className={flow.footer}>
        <Button
          type="button"
          variant="ghost"
          disabled={action.isPending}
          onClick={() => {
            if (step === 0) onCancel();
            else {
              action.reset();
              setStep(step - 1);
            }
          }}
        >
          {step ? (
            <>
              <ArrowLeft size={16} aria-hidden="true" />
              Back
            </>
          ) : (
            "Cancel"
          )}
        </Button>
        <Button
          type="submit"
          loading={action.isPending}
          disabled={step === 1 && teamRequired && !teams.length}
        >
          {step < 2 ? (
            <>
              Continue
              <ArrowRight size={16} aria-hidden="true" />
            </>
          ) : kind === "carbon" ? (
            "Send invitation"
          ) : (
            "Create Silicon"
          )}
        </Button>
      </div>
    </form>
  );
}
