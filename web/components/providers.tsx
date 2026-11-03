"use client";
import { useEffect, useState, type ReactNode } from "react";
import { startSquircleRuntime } from "@/lib/squircle/core";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
export function Providers({ children }: { children: ReactNode }) {
  useEffect(() => startSquircleRuntime(), []);
  const [client] = useState(
    () =>
      new QueryClient({
        defaultOptions: {
          queries: { staleTime: 10000, refetchOnWindowFocus: true, retry: 1 },
          mutations: { retry: false },
        },
      }),
  );
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}
