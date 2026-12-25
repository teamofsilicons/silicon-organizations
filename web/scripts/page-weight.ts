/** What the first visit downloads, compressed, for the landing page and the signed-in app. */
import { chromium } from "@playwright/test";
import { signIn } from "./fixture-session";
const base = process.env.SCREENS_BASE || "http://localhost:8661";
async function main() {
  const browser = await chromium.launch();
  try {
    for (const signedIn of [false, true]) {
      const context = await browser.newContext();
      if (signedIn) await signIn(context, base);
      const page = await context.newPage();
      await page.route("**/api/orgs/**", (route) =>
        route.fulfill({
          json: {
            account: { uuid: "a", id: "c:a", kind: "carbon", display_name: "A" },
            organizations: [],
            invites: [],
          },
        }),
      );
      const network = await context.newCDPSession(page);
      await network.send("Network.enable");
      const types = new Map<string, string>();
      const sizes: Record<string, number> = {};
      network.on("Network.responseReceived", (event) =>
        types.set(event.requestId, event.type),
      );
      network.on("Network.loadingFinished", (event) => {
        const type = types.get(event.requestId) ?? "Other";
        sizes[type] = (sizes[type] ?? 0) + event.encodedDataLength;
      });
      await page.goto(base, { waitUntil: "networkidle" });
      console.log(signedIn ? "app    " : "landing", sizes);
      await context.close();
    }
  } finally {
    await browser.close();
  }
}
void main();
