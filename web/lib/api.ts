"use client";
import { useRef } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { Me, OrgDetail } from "./types";
export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
    public hint?: string,
  ) {
    super(message);
  }
}
export async function api<T>(
  path: string,
  options: {
    method?: string;
    body?: unknown;
    key?: string;
    signal?: AbortSignal;
  } = {},
): Promise<T> {
  const response = await fetch(`/api/orgs${path}`, {
    method: options.method ?? "GET",
    credentials: "same-origin",
    headers: {
      Accept: "application/json",
      ...(options.body ? { "Content-Type": "application/json" } : {}),
      ...(options.key ? { "Idempotency-Key": options.key } : {}),
    },
    body: options.body ? JSON.stringify(options.body) : undefined,
    signal: options.signal,
  });
  if (response.status === 204) return null as T;
  const result = await response
    .json()
    .catch(() => ({
      error: {
        message: `The service returned an unreadable response (${response.status}).`,
      },
    }));
  if (!response.ok)
    throw new ApiError(
      response.status,
      result.error?.code ?? "request_failed",
      result.error?.message ??
        result.message ??
        "This action could not be completed.",
      result.error?.hint,
    );
  return result as T;
}
export const useMe = () =>
  useQuery({ queryKey: ["me"], queryFn: () => api<Me>("/me"), retry: false });
export const useOrganization = (org: string | null) =>
  useQuery({
    queryKey: ["org", org],
    queryFn: () => api<OrgDetail>(`/orgs/${encodeURIComponent(org!)}`),
    enabled: !!org,
    retry: false,
  });
export function useAction<T = unknown>(path: string) {
  const client = useQueryClient();
  const key = useRef<{ signature: string; key: string } | null>(null);
  return useMutation<T, ApiError, Record<string, unknown>>({
    mutationFn: (body) => {
      const signature = JSON.stringify([path, body]);
      if (key.current?.signature !== signature)
        key.current = { signature, key: crypto.randomUUID() };
      return api<T>(path, { method: "POST", body, key: key.current.key });
    },
    gcTime: 0,
    onSuccess: () => {
      // The address book only changes through contacts, and every name on screen reads it.
      void client.invalidateQueries({
        queryKey: ["people"],
        predicate: (query) =>
          path.startsWith("/contacts") || query.queryKey[2] !== "saved",
      });
      key.current = null;
      void client.invalidateQueries({ queryKey: ["org"] });
      void client.invalidateQueries({ queryKey: ["me"] });
      void client.invalidateQueries({ queryKey: ["logs"] });
    },
  });
}
export function message(error: unknown): string {
  return error instanceof ApiError
    ? `${error.message}${error.hint ? ` ${error.hint}` : ""}`
    : error instanceof Error
      ? error.message
      : "This action could not be completed. Please retry.";
}
