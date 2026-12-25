"use client";
import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { startLiveStream } from "./live-stream";

export function useLiveUpdates(org: string | null, account: string | undefined) {
  const client = useQueryClient();
  useEffect(() => {
    if (!org || !account) return;
    let stop: (() => void) | undefined;
    let disposed = false;
    const refresh = () => {
      void client.invalidateQueries({ queryKey: ["org", org] });
      void client.invalidateQueries({ queryKey: ["logs", org] });
      void client.invalidateQueries({ queryKey: ["me"] });
    };
    const closed = () => {
      void (async () => {
        await client.cancelQueries();
        if (disposed) return;
        client.removeQueries({ queryKey: ["org"] });
        client.removeQueries({ queryKey: ["logs"] });
        await client.invalidateQueries({ queryKey: ["me"] });
      })();
    };
    // Opening or returning to the page needs no extra read here: every new stream reconciles once it is ready.
    const visibility = () => {
      stop?.();
      stop = undefined;
      if (document.visibilityState === "hidden") return;
      stop = startLiveStream({
        org,
        account,
        refresh,
        closed,
        accountChanged: () => {
          client.clear();
          window.location.reload();
        },
      });
    };
    visibility();
    document.addEventListener("visibilitychange", visibility);
    return () => {
      disposed = true;
      stop?.();
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [org, account, client]);
}
