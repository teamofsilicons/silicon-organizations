"use client";
import { Providers } from "@/components/providers";
import { Workspace } from "./workspace";

/** The signed-in app as one bundle, which the landing page never loads. */
export default function App({
  backend,
  briefcase,
}: {
  backend: string;
  briefcase: string;
}) {
  return (
    <Providers backend={backend}>
      <Workspace briefcase={briefcase} />
    </Providers>
  );
}
