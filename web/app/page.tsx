import { cookies } from "next/headers";
import { Landing } from "@/components/landing/landing";
import { App } from "@/components/orgs/app-loader";
import { briefcasePages } from "@/lib/server/endpoints";
import { preload } from "@/lib/server/preload";
import { SESSION_COOKIE } from "@/lib/server/session";

type Query = Record<string, string | string[] | undefined>;
const one = (value: string | string[] | undefined) =>
  typeof value === "string" ? value : undefined;

/** The public page for a browser without a session, the app for one with it, both drawn by the server. */
export default async function Page({
  searchParams,
}: {
  searchParams: Promise<Query>;
}) {
  const query = await searchParams;
  const signedIn = (await cookies()).has(SESSION_COOKIE);
  const state = signedIn ? await preload(one(query.org)) : null;
  if (!state) return <Landing reason={one(query.signin)} />;
  return <App state={state} briefcase={briefcasePages()} />;
}
