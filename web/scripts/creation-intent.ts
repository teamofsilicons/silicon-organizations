/** Browser regression for the signed-out creation handoff; all API data is synthetic. */
import assert from "node:assert/strict";
import { chromium } from "@playwright/test";
import { signIn } from "./fixture-session";

const base = process.env.SCREENS_BASE || "http://localhost:8661";
const personal = {
  uuid: "personal-fixture",
  id: "c:alex",
  kind: "carbon",
  display_name: "Alex",
};
const work = { ...personal, id: "c:alex.studio", org_id: "studio" };

async function main() {
  const browser = await chromium.launch();
  const context = await browser.newContext({ reducedMotion: "reduce" });
  const page = await context.newPage();
  let signedIn = false;
  let account = personal;
  try {
    await page.route("**/api/orgs/**", async (route) => {
      if (!signedIn) {
        await route.fulfill({ status: 401, json: { error: "not signed in" } });
      } else {
        await route.fulfill({
          json: { account, organizations: [], invites: [] },
        });
      }
    });
    // Simulate a successful Accounts sign-in while following the real link's
    // return_to value. No account or external service is contacted.
    await page.route("**/auth/start**", async (route) => {
      const target = new URL(route.request().url()).searchParams.get(
        "return_to",
      );
      assert.equal(target, "/?create=1");
      signedIn = true;
      await signIn(context, base);
      await route.fulfill({ status: 302, headers: { Location: target } });
    });
    await page.goto(base);
    const create = page
      .getByRole("link", { name: "Create an organization" })
      .first();
    await create.click();
    const dialog = page.getByRole("dialog", { name: "Create an organization" });
    await dialog.waitFor();
    assert.equal(new URL(page.url()).searchParams.has("create"), false);
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "hidden" });
    await page.reload();
    await page
      .getByRole("heading", { name: "Your organizations", exact: true })
      .waitFor();
    assert.equal(
      await dialog.count(),
      0,
      "closing or reloading must not reopen the form",
    );

    // Unrelated URL state remains, and work accounts get existing guidance.
    account = work;
    await page.goto(`${base}/?create=1&source=fixture#example`);
    await page
      .getByText("You are using a work account.", { exact: false })
      .waitFor();
    await page.waitForFunction(
      () => !new URL(location.href).searchParams.has("create"),
    );
    assert.equal(await dialog.count(), 0);
    const url = new URL(page.url());
    assert.equal(url.searchParams.has("create"), false);
    assert.equal(url.searchParams.get("source"), "fixture");
    assert.equal(url.hash, "#example");
    console.log(
      "Creation intent: landing handoff, dismissal/reload, and work-account guidance passed.",
    );
  } finally {
    await context.close();
    await browser.close();
  }
}
void main();
