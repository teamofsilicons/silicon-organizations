import { toBackend } from "@/lib/server/endpoints";

export function GET(request: Request) {
  return toBackend("/v1/session/start", request);
}
