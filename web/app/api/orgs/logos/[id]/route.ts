import { toBackend } from "@/lib/server/endpoints";

/** The backend serves logos now. Other apps may have saved a link to one from before. */
export async function GET(
  _request: Request,
  { params }: { params: Promise<{ id: string }> },
) {
  return toBackend(`/v1/logos/${encodeURIComponent((await params).id)}`);
}
