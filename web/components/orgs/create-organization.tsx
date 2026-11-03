"use client";
import { useEffect, useRef, useState } from "react";
import Image from "next/image";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, ArrowRight, Building2, Check } from "lucide-react";
import { ApiError, api } from "@/lib/api";
import {
  usePendingCreation,
  type PendingCreation,
} from "@/lib/pending-creation";
import type { Account, Organization } from "@/lib/types";
import { Alert, Button, Checkbox, Input, Problem } from "./parts";
import { LogoUpload, type LogoValue } from "./logo-upload";
import { WizardSteps } from "./wizard-steps";
import styles from "./organization-form.module.css";
const identifier = /^[a-z0-9_-]{3,30}$/;
function suggest(value: string) {
  return value
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 30);
}
export function CreateOrganization({
  account,
  onCreated,
  onCancel,
  onBusyChange,
}: {
  account: Account;
  onCreated: (org: string) => void;
  onCancel: () => void;
  onBusyChange?: (busy: boolean) => void;
}) {
  const [step, setStep] = useState(0);
  const [name, setName] = useState("");
  const [id, setId] = useState("");
  const [idEdited, setIdEdited] = useState(false);
  const [handle, setHandle] = useState(
    account.id?.split(":")[1]?.split(".")[0] ?? "",
  );
  const [logo, setLogo] = useState<LogoValue>({ url: "" });
  const [uploading, setUploading] = useState(false);
  const [handoff, setHandoff] = useState<{
    stk: string;
    org: string;
    workId: string;
  } | null>(null);
  const [showKey, setShowKey] = useState(false);
  const [keySaved, setKeySaved] = useState(false);
  const [copied, setCopied] = useState(false);
  const [copyError, setCopyError] = useState<string | null>(null);
  const secretInput = useRef<HTMLInputElement>(null);
  const hasSecret = handoff !== null;
  const [lookup, setLookup] = useState("");
  const title = useRef<HTMLHeadingElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const client = useQueryClient();
  const recovery = usePendingCreation(account.uuid);
  const recovering = recovery.pending !== null;
  const submitting = useRef(false);
  const create = useMutation({
    mutationFn: async (attempt: PendingCreation) => {
      recovery.save(attempt);
      try {
        return await api<{
          org?: Organization;
          org_id?: string;
          stk?: string;
          work_account?: Account;
        }>("/orgs", {
          method: "POST",
          body: attempt.body,
          key: attempt.key,
        });
      } catch (error) {
        // Only the server can establish that no durable org reservation exists.
        // A timeout or authorization error alone does not prove it is safe to reset.
        try {
          const status = await api<{ status: string }>(
            `/creations/status?key=${encodeURIComponent(attempt.key)}`,
          );
          if (
            status.status === "none" &&
            error instanceof ApiError &&
            [400, 403, 409, 413, 415, 422].includes(error.status)
          )
            recovery.save(null);
        } catch {
          /* Keep the exact operation so sign-in/network recovery can resume it. */
        }
        throw error;
      }
    },
    onSuccess: (result, attempt) => {
      const org = result.org?.org_id ?? result.org_id ?? attempt.body.org_id;
      if (result.stk) {
        setHandoff({
          stk: result.stk,
          org,
          workId: result.work_account?.id ?? `si:${attempt.body.handle}.${org}`,
        });
        // Keep the recovery request until acknowledgment, but never put the key
        // in storage or leave it in the mutation's cached response object.
        delete result.stk;
        return;
      }
      recovery.save(null);
      void client.invalidateQueries({ queryKey: ["me"] });
      void client.invalidateQueries({ queryKey: ["org"] });
      onCreated(org);
    },
    gcTime: 0,
  });
  function submit(attempt: PendingCreation) {
    // Close the same-event-loop gap before React renders isPending.
    if (submitting.current || hasSecret) return;
    submitting.current = true;
    void create
      .mutateAsync(attempt)
      .catch(() => {})
      .finally(() => {
        submitting.current = false;
      });
  }
  useEffect(() => {
    const timer = setTimeout(() => setLookup(id), 300);
    return () => clearTimeout(timer);
  }, [id]);
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
    content.current?.scrollTo({ top: 0 });
    title.current?.closest('[role="dialog"]')?.scrollTo({ top: 0 });
  }, [step, recovering, hasSecret]);
  const available = useQuery({
    queryKey: ["org-availability", lookup],
    queryFn: () =>
      api<{ available: boolean }>(
        `/orgs/availability/${encodeURIComponent(lookup)}`,
      ),
    enabled: identifier.test(lookup),
    retry: false,
    staleTime: 0,
  });
  useEffect(() => {
    onBusyChange?.(create.isPending || uploading || hasSecret);
  }, [create.isPending, uploading, hasSecret, onBusyChange]);
  useEffect(() => {
    if (!hasSecret) return;
    const keepKeyVisible = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", keepKeyVisible);
    return () => window.removeEventListener("beforeunload", keepKeyVisible);
  }, [hasSecret]);
  const checking = id !== lookup || available.isFetching;
  const idReady =
    identifier.test(id) &&
    id === lookup &&
    !available.isFetching &&
    !available.isError &&
    available.data?.available === true;
  const accountId = `${account.kind === "silicon" ? "si" : "c"}:${handle || "your-name"}.${id || "organization"}`;
  const basicReady = name.trim().length > 0 && !uploading;
  const nextReady =
    step === 0 ? basicReady : idReady && identifier.test(handle);
  if (handoff) {
    return (
      <div className={styles.form}>
        <div ref={content} className={styles.scrollContent}>
          <WizardSteps
            steps={["Organization created", "Save key"]}
            current={1}
          />
          <div className={styles.intro}>
            <h2 ref={title} tabIndex={-1}>
              Save your work Silicon key
            </h2>
            <p>
              Your organization is ready. Save this key before continuing; it
              signs into your new work Silicon.
            </p>
          </div>
          <div className={styles.identityPreview}>
            <span>Your work Silicon</span>
            <strong>{handoff.workId}</strong>
          </div>
          <Input
            ref={secretInput}
            label="Work Silicon key"
            value={handoff.stk}
            type={showKey ? "text" : "password"}
            readOnly
            autoComplete="off"
            spellCheck={false}
            onFocus={(event) => event.target.select()}
          />
          <div className={styles.secretActions}>
            <Button
              type="button"
              variant="secondary"
              onClick={() => {
                setCopyError(null);
                if (!navigator.clipboard) {
                  setShowKey(true);
                  setCopyError(
                    "Select the key and copy it manually. Clipboard access is unavailable in this browser.",
                  );
                  return;
                }
                void navigator.clipboard
                  .writeText(handoff.stk)
                  .then(() => setCopied(true))
                  .catch(() => {
                    setShowKey(true);
                    secretInput.current?.focus();
                    secretInput.current?.select();
                    setCopyError(
                      "Select the key and copy it manually. Clipboard access was denied.",
                    );
                  });
              }}
            >
              {copied ? "Key copied" : "Copy key"}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() => setShowKey(!showKey)}
            >
              {showKey ? "Hide key" : "Show key"}
            </Button>
          </div>
          {copyError ? (
            <Alert title="Copy the key manually">{copyError}</Alert>
          ) : null}
          <p className={styles.hint}>
            Store it in your password manager or another secure place.
            Organization admins can rotate it later.
          </p>
          <Checkbox
            label="I have saved this key securely"
            checked={keySaved}
            onCheckedChange={(value) => setKeySaved(value === true)}
          />
        </div>
        <div className={styles.footer}>
          <span className={styles.hint}>
            Keep this page open until the key is saved.
          </span>
          <Button
            type="button"
            disabled={!keySaved}
            onClick={() => {
              recovery.save(null);
              const org = handoff.org;
              setHandoff(null);
              create.reset();
              void client.invalidateQueries({ queryKey: ["me"] });
              void client.invalidateQueries({ queryKey: ["org"] });
              onCreated(org);
            }}
          >
            Continue to organization
          </Button>
        </div>
      </div>
    );
  }
  if (recovery.pending) {
    const attempt = recovery.pending;
    return (
      <div className={styles.form}>
        <div ref={content} className={styles.scrollContent}>
          <WizardSteps
            steps={["Organization", "Work account", "Review"]}
            current={2}
          />
          <div className={styles.intro}>
            <h2 ref={title} tabIndex={-1}>
              {create.isPending
                ? "Creating your organization…"
                : "Finish setting up your organization"}
            </h2>
            <p>
              {create.isPending
                ? "Your organization and work account are being prepared."
                : "An earlier creation request is saved. Resume it with the same details to finish safely."}
            </p>
          </div>
          <dl className={styles.review}>
            <div>
              <dt>Organization</dt>
              <dd>{attempt.body.name}</dd>
            </div>
            <div>
              <dt>Permanent ID</dt>
              <dd>{attempt.body.org_id}</dd>
            </div>
            <div>
              <dt>Work account</dt>
              <dd>
                {account.kind === "silicon" ? "si" : "c"}:{attempt.body.handle}.
                {attempt.body.org_id}
              </dd>
            </div>
          </dl>
          <Problem error={create.error} />
          <p className={styles.hint}>
            These details are saved for {account.id} in this browser tab. You
            can return here after a connection interruption or reload.
          </p>
        </div>
        <div className={styles.footer}>
          <Button
            type="button"
            variant="ghost"
            disabled={create.isPending}
            onClick={onCancel}
          >
            Close for now
          </Button>
          <Button
            type="button"
            loading={create.isPending}
            onClick={() => submit(attempt)}
          >
            Resume creation
          </Button>
        </div>
      </div>
    );
  }
  return (
    <form
      className={styles.form}
      onSubmit={(event) => {
        event.preventDefault();
        if (step < 2) {
          if (nextReady) setStep(step + 1);
          return;
        }
        const attempt = recovery.pending ?? {
          key: crypto.randomUUID(),
          createdAt: Date.now(),
          body: {
            org_id: id,
            name: name.trim(),
            handle,
            ...(logo.id
              ? { logo_id: logo.id }
              : { logo_url: logo.url || null }),
          },
        };
        submit(attempt);
      }}
    >
      <div ref={content} className={styles.scrollContent}>
        <WizardSteps
          steps={["Organization", "Work account", "Review"]}
          current={step}
        />
        <div className={styles.intro}>
          <h2 ref={title} tabIndex={-1}>
            {
              [
                "Make it yours",
                "Choose your work identity",
                "Ready to bring your team together?",
              ][step]
            }
          </h2>
          <p>
            {
              [
                "Give your organization a name. You can add a logo now or later.",
                "Your org ID is permanent. It becomes the ending of every work account in this organization.",
                "Check the details below. You’ll become the first owner, then switch to your new work account.",
              ][step]
            }
          </p>
        </div>
        {step === 0 ? (
          <div className={styles.fields}>
            <Input
              label="Organization name"
              placeholder="Acme Studio"
              autoComplete="organization"
              value={name}
              required
              maxLength={100}
              onChange={(event) => {
                setName(event.target.value);
                if (!idEdited) setId(suggest(event.target.value));
              }}
            />
            <LogoUpload
              value={logo}
              onChange={setLogo}
              onBusyChange={setUploading}
            />
          </div>
        ) : null}
        {step === 1 ? (
          <div className={styles.fields}>
            <Input
              label="Organization ID"
              value={id}
              onChange={(event) => {
                setId(event.target.value.toLowerCase());
                setIdEdited(true);
              }}
              required
              minLength={3}
              maxLength={30}
              pattern="[a-z0-9_-]{3,30}"
              autoCapitalize="none"
              spellCheck={false}
              error={
                identifier.test(id) &&
                !checking &&
                available.data?.available === false
                  ? "This ID is already taken. Try another name or add a short suffix."
                  : undefined
              }
              description="3–30 letters, numbers, hyphens or underscores. This cannot be changed later."
            />
            <div className={styles.available} role="status">
              {identifier.test(id) ? (
                checking ? (
                  "Checking availability…"
                ) : available.data?.available ? (
                  <>
                    <Check size={14} />
                    {id} is available
                  </>
                ) : available.isError ? (
                  "Availability could not be checked. Try again in a moment."
                ) : null
              ) : (
                "Choose at least 3 characters for your organization ID."
              )}
            </div>
            {available.isError ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => void available.refetch()}
              >
                Check again
              </Button>
            ) : null}
            <Input
              label="Your work handle"
              value={handle}
              onChange={(event) => setHandle(event.target.value.toLowerCase())}
              required
              minLength={3}
              maxLength={30}
              pattern="[a-z0-9_-]{3,30}"
              autoCapitalize="none"
              spellCheck={false}
              description="Your name inside this organization. You can change this handle later."
            />
            <div className={styles.identityPreview}>
              <span>Your new work account</span>
              <strong>{accountId}</strong>
              <span>
                Linked to {account.id}. Your personal and work accounts keep
                separate app data.
              </span>
            </div>
          </div>
        ) : null}
        {step === 2 ? (
          <div className={styles.fields}>
            <div className={styles.reviewIdentity}>
              <div className={styles.logoPreview}>
                {logo.url ? (
                  <Image
                    src={logo.url}
                    alt="Organization logo"
                    width={78}
                    height={78}
                    unoptimized
                  />
                ) : (
                  <Building2 size={28} />
                )}
              </div>
              <div>
                <h3>{name.trim()}</h3>
                <p>{id}</p>
              </div>
            </div>
            <dl className={styles.review}>
              <div>
                <dt>Organization ID</dt>
                <dd>{id} · permanent</dd>
              </div>
              <div>
                <dt>Your work account</dt>
                <dd>{accountId}</dd>
              </div>
              <div>
                <dt>Your role</dt>
                <dd>Owner</dd>
              </div>
              <div>
                <dt>Linked account</dt>
                <dd>{account.id}</dd>
              </div>
            </dl>
            <Alert title="Your organization starts with you">
              After creation, switch to your work account to invite people,
              create teams and choose app access.
            </Alert>
          </div>
        ) : null}
        <Problem error={create.error} />
      </div>
      <div className={styles.footer}>
        <Button
          type="button"
          variant="ghost"
          disabled={create.isPending || uploading}
          onClick={() => (step > 0 ? setStep(step - 1) : onCancel())}
        >
          {step > 0 ? (
            <>
              <ArrowLeft size={15} />
              Back
            </>
          ) : (
            "Cancel"
          )}
        </Button>
        <div className={styles.footerRight}>
          <span className={styles.hint}>{step + 1} of 3</span>
          <Button
            type="submit"
            loading={create.isPending}
            disabled={step < 2 ? !nextReady : uploading}
          >
            {step === 2 ? (
              create.isError ? (
                "Retry creation"
              ) : (
                "Create organization"
              )
            ) : (
              <>
                Continue
                <ArrowRight size={15} />
              </>
            )}
          </Button>
        </div>
      </div>
    </form>
  );
}
