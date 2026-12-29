import { Invitation } from "@/components/orgs/invitation";
import { Providers } from "@/components/providers";
import { organizationsBackend } from "@/lib/server/endpoints";
export const metadata = {
  title: "Organization invitation",
  referrer: "no-referrer" as const,
};
export default async function Page({
  params,
  searchParams,
}: {
  params: Promise<{ id: string }>;
  searchParams: Promise<{ accept?: string }>;
}) {
  const [{ id }, { accept }] = await Promise.all([params, searchParams]);
  return (
    <Providers backend={organizationsBackend()}>
      <Invitation id={id} outcome={accept} />
    </Providers>
  );
}
