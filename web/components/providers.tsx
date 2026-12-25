"use client";
import { useState, type ReactNode } from "react";
import {
  HydrationBoundary,
  QueryClient,
  QueryClientProvider,
  type DehydratedState,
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

/** Photos and logos come from other sites, which need not learn where they are shown. */
const Picture = (props: SiliconImageProps) => (
  <SiliconImg {...props} referrerPolicy="no-referrer" />
);

/** `state` is what the server already read, so the first page draws without asking again. */
export function Providers({
  children,
  state,
}: {
  children: ReactNode;
  state?: DehydratedState;
}) {
  const [client] = useState(
    () =>
      new QueryClient({
        defaultOptions: {
          queries: { staleTime: 10000, refetchOnWindowFocus: true, retry: 1 },
          mutations: { retry: false },
        },
      }),
  );
  return (
    <QueryClientProvider client={client}>
      <HydrationBoundary state={state}>
        <SiliconProvider image={Picture}>
          <ToastStackProvider>
            {children}
            <ToastStack />
          </ToastStackProvider>
        </SiliconProvider>
      </HydrationBoundary>
    </QueryClientProvider>
  );
}
