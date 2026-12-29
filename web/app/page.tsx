import { cookies } from "next/headers";
import { Landing } from "@/components/landing/landing";
import { App } from "@/components/orgs/app-loader";
import { briefcasePages, organizationsBackend } from "@/lib/server/endpoints";

type Query = Record<string, string | string[] | undefined>;
const one = (value: string | string[] | undefined) =>
  typeof value === "string" ? value : undefined;

/**
 * The public page, or the app for a browser that is signed in. The backend sets this cookie beside the sign-in, which
 * only it can read. The cookie decides which page to draw and nothing else.
 */
export default async function Page({
  searchParams,
}: {
  searchParams: Promise<Query>;
}) {
  const query = await searchParams;
  if (!(await cookies()).has("so_signed_in"))
    return <Landing reason={one(query.signin)} />;
  return <App backend={organizationsBackend()} briefcase={briefcasePages()} />;
}
