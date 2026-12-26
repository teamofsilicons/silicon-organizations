"use client";
import type { DehydratedState } from "@tanstack/react-query";
import { Providers } from "@/components/providers";
import { Workspace } from "./workspace";

/** The signed-in app as one bundle, which the landing page never loads. */
export default function App({
  state,
  briefcase,
}: {
  state: DehydratedState;
  briefcase: string;
}) {
  return (
    <Providers state={state}>
      <Workspace briefcase={briefcase} />
    </Providers>
  );
}
