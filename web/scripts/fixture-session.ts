/** A signed-in browser for the fixture scripts. The site draws the app for it; the scripts answer for the backend. */
import type { BrowserContext } from "@playwright/test";

export const signIn = (context: BrowserContext, base: string) =>
  context.addCookies([{ name: "so_signed_in", value: "1", url: base }]);
