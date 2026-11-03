"use client";
import { useEffect, useRef, useState } from "react";
import Image from "next/image";
import { Building2, Check, ImagePlus, Upload, X } from "lucide-react";
import { ApiError, message } from "@/lib/api";
import { Alert, Button, Input } from "./parts";
import styles from "./organization-form.module.css";

export interface LogoValue {
  id?: string;
  url: string;
}
export function LogoUpload({
  value,
  onChange,
  disabled = false,
  onBusyChange,
}: {
  value: LogoValue;
  onChange: (value: LogoValue) => void;
  disabled?: boolean;
  onBusyChange?: (busy: boolean) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const pending = useRef<{ file: File; key: string } | null>(null);
  const controller = useRef<AbortController | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [canRetry, setCanRetry] = useState(false);
  const [removed, setRemoved] = useState<LogoValue | null>(null);
  const [dragging, setDragging] = useState(false);
  const [preview, setPreview] = useState<string | null>(null);
  const [url, setUrl] = useState("");
  useEffect(() => () => controller.current?.abort(), []);
  useEffect(
    () => () => {
      if (preview) URL.revokeObjectURL(preview);
    },
    [preview],
  );
  async function upload(file: File, retry = false) {
    if (disabled || busy) return;
    setError(null);
    setCanRetry(false);
    if (!["image/png", "image/jpeg", "image/webp"].includes(file.type)) {
      setError(
        "Choose a PNG, JPEG or WebP image. SVG, GIF and animated images are not supported.",
      );
      return;
    }
    if (file.size > 2 * 1024 * 1024 || file.size === 0) {
      setError(
        file.size === 0
          ? "This file is empty. Choose another image."
          : "This image is larger than 2 MB. Resize or compress it and try again.",
      );
      return;
    }
    if (!retry || pending.current?.file !== file)
      pending.current = { file, key: crypto.randomUUID() };
    setPreview(URL.createObjectURL(file));
    setBusy(true);
    onBusyChange?.(true);
    controller.current = new AbortController();
    try {
      const response = await fetch("/api/orgs/logos", {
        method: "POST",
        credentials: "same-origin",
        headers: {
          "Content-Type": file.type,
          "Idempotency-Key": pending.current!.key,
        },
        body: file,
        signal: controller.current.signal,
      });
      const result = await response.json();
      if (!response.ok)
        throw new ApiError(
          response.status,
          result.error?.code ?? "upload_failed",
          result.error?.message ?? "The image could not be uploaded.",
          result.error?.hint,
        );
      onChange({ id: result.id, url: result.logo_url });
      pending.current = null;
      setRemoved(null);
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError")) {
        setError(message(error));
        setCanRetry(true);
      }
    } finally {
      setPreview(null);
      setBusy(false);
      onBusyChange?.(false);
    }
  }
  function remove() {
    setRemoved(value);
    onChange({ url: "" });
    setUrl("");
    setError(null);
    pending.current = null;
  }
  return (
    <div className={styles.logoControl}>
      <span className={styles.logoLabel}>
        Organization logo <span className={styles.hint}>· optional</span>
      </span>
      <div
        className={styles.logoArea}
        data-dragging={dragging || undefined}
        onDragOver={(event) => {
          event.preventDefault();
          if (!disabled && !busy) setDragging(true);
        }}
        onDragLeave={() => setDragging(false)}
        onDrop={(event) => {
          event.preventDefault();
          setDragging(false);
          const file = event.dataTransfer.files[0];
          if (file) void upload(file);
        }}
      >
        <div className={styles.logoPreview}>
          {preview || value.url ? (
            <Image
              src={preview || value.url}
              alt="Organization logo preview"
              width={78}
              height={78}
              unoptimized
            />
          ) : (
            <Building2 size={29} strokeWidth={1.4} />
          )}
        </div>
        <div className={styles.logoActions}>
          <div className={styles.logoButtons}>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={disabled}
              loading={busy}
              onClick={() => input.current?.click()}
            >
              {value.url ? <ImagePlus size={15} /> : <Upload size={15} />}{" "}
              {busy ? "Uploading…" : value.url ? "Change logo" : "Upload image"}
            </Button>
            {value.url && !busy ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                disabled={disabled}
                onClick={remove}
              >
                <X size={14} />
                Remove
              </Button>
            ) : null}
          </div>
          <span className={styles.logoStatus} role="status">
            {busy ? (
              "Preparing your image…"
            ) : value.id ? (
              <>
                <Check size={12} style={{ display: "inline" }} /> Ready to save
                with your organization
              </>
            ) : (
              "Drop an image here, or choose a file."
            )}
          </span>
          <span className={styles.logoStatus}>
            PNG, JPEG or WebP · up to 2 MB · still images only
          </span>
        </div>
        <input
          ref={input}
          type="file"
          className={styles.fileInput}
          accept="image/png,image/jpeg,image/webp"
          aria-label="Choose an organization logo"
          disabled={disabled || busy}
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) void upload(file);
          }}
        />
      </div>
      {error ? (
        <Alert tone="danger" title="Logo upload needs attention">
          {error}
          {canRetry ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                if (pending.current) void upload(pending.current.file, true);
              }}
            >
              Retry upload
            </Button>
          ) : null}
        </Alert>
      ) : null}
      {removed && !value.url ? (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => {
            onChange(removed);
            setRemoved(null);
          }}
        >
          Undo logo removal
        </Button>
      ) : null}
      <details className={styles.urlDisclosure}>
        <summary>Use an image URL instead</summary>
        <div>
          <Input
            label="HTTPS image URL"
            type="url"
            maxLength={2048}
            value={url}
            onChange={(event) => setUrl(event.target.value)}
            disabled={disabled || busy}
            placeholder="https://example.com/logo.png"
          />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={disabled || busy || !url}
            onClick={() => {
              try {
                const parsed = new URL(url);
                if (
                  parsed.protocol !== "https:" ||
                  parsed.username ||
                  parsed.password
                )
                  throw new Error();
                onChange({ url: parsed.toString() });
                pending.current = null;
                setError(null);
              } catch {
                setError(
                  "Enter an HTTPS image URL without a username or password.",
                );
              }
            }}
          >
            Use URL
          </Button>
        </div>
      </details>
    </div>
  );
}
