"use client";
import { useState, type ReactNode } from "react";
import {
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import {
  SiliconImg,
  SiliconProvider,
  type SiliconImageProps,
} from "@teamofsilicons/silicon-ui/provider";
import {
  ToastStack,
  ToastStackProvider,
} from "@teamofsilicons/silicon-ui/toast-stack";
import { setBackend } from "@/lib/backend";

/** Photos and logos come from other sites, which need not learn where they are shown. */
const Picture = (props: SiliconImageProps) => (
  <SiliconImg {...props} referrerPolicy="no-referrer" />
);

/** `backend` is the address this page calls. */
export function Providers({
  children,
  backend,
}: {
  children: ReactNode;
  backend: string;
}) {
  const [client] = useState(() => {
    setBackend(backend);
    return new QueryClient({
      defaultOptions: {
        queries: { staleTime: 10000, refetchOnWindowFocus: true, retry: 1 },
        mutations: { retry: false },
      },
    });
  });
  return (
    <QueryClientProvider client={client}>
      <SiliconProvider image={Picture}>
        <ToastStackProvider>
          {children}
          <ToastStack />
        </ToastStackProvider>
      </SiliconProvider>
    </QueryClientProvider>
  );
}
