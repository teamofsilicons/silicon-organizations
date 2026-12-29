let origin = "";
/** The server knows the address and gives it to the page, so one build works for any company. See `Providers`. */
export function setBackend(address: string) {
  origin = address;
}
/** `path` starts with /v1. Requests need `credentials: "include"`: the sign-in is a cookie of the backend. */
export const backendUrl = (path: string) => `${origin}${path}`;
