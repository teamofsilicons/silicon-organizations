/** Real browser regression using synthetic Silicon identity and creation replies only. */
import { chromium, expect } from "@playwright/test";
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { signIn } from "./fixture-session";
const base = process.env.SCREENS_BASE || "http://localhost:8661";
async function main() {
  await mkdir(".screens", { recursive: true });
  await mkdir("../.dev", { recursive: true });
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({
      viewport: { width: 390, height: 844 },
    });
    await signIn(context, base);
    const page = await context.newPage();
    const requests: { key: string; body: unknown }[] = [];
    const errors: string[] = [];
    const secret = "synthetic-work-key-never-persist";
    page.on("pageerror", (e) => errors.push(e.message));
    await page.route("**/api/orgs/**", async (route) => {
      const path = new URL(route.request().url()).pathname;
      let data: unknown = {};
      let status = 200;
      if (path.endsWith("/me"))
        data = {
          account: {
            uuid: "silicon-creator",
            id: "si:bot",
            kind: "silicon",
            display_name: "Synthetic creator",
          },
          organizations: [],
          invites: [],
        };
      else if (path.includes("/availability/")) data = { available: true };
      else if (
        path === "/api/orgs/orgs" &&
        route.request().method() === "POST"
      ) {
        requests.push({
          key: route.request().headers()["idempotency-key"],
          body: route.request().postDataJSON(),
        });
        await new Promise((resolve) => setTimeout(resolve, 300));
        data = {
          org_id: "silicon-studio",
          stk: secret,
          work_account: { id: "si:bot.silicon-studio", kind: "silicon" },
        };
      } else if (path === "/api/orgs/orgs/silicon-studio") {
        status = 403;
        data = {
          error: {
            code: "work_account_required",
            message: "Switch to work identity",
          },
        };
      }
      await route.fulfill({ status, json: data });
    });
    await page.goto(base);
    await page
      .getByRole("button", { name: "Create an org", exact: true })
      .first()
      .click();
    await page
      .getByLabel("Organization name", { exact: true })
      .fill("Silicon Studio");
    await page.getByRole("button", { name: "Continue", exact: true }).click();
    await expect(
      page.getByRole("button", { name: "Continue", exact: true }),
    ).toBeEnabled();
    await page.getByRole("button", { name: "Continue", exact: true }).click();
    await page
      .getByRole("dialog")
      .locator("form")
      .evaluate((form) => {
        form.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
        form.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
    const heading = page.getByRole("heading", {
      name: "Save your work Silicon key",
    });
    await expect(heading).toBeVisible();
    assert.equal(requests.length, 1, "Double submit sent multiple requests");
    await expect(
      page.getByRole("button", { name: "Continue to organization" }),
    ).toBeDisabled();
    const storage = await page.evaluate(() =>
      JSON.stringify({
        session: { ...sessionStorage },
        local: { ...localStorage },
      }),
    );
    assert(!storage.includes(secret));
    assert(storage.includes(requests[0].key));
    await page.evaluate(() => {
      navigator.clipboard.writeText = async (value: string) => {
        (window as unknown as { __copied?: string }).__copied = value;
      };
    });
    await page.getByRole("button", { name: "Copy key", exact: true }).click();
    await expect(
      page.getByRole("button", { name: "Key copied", exact: true }),
    ).toBeVisible();
    assert.equal(
      await page.evaluate(
        () => (window as unknown as { __copied?: string }).__copied,
      ),
      secret,
    );
    await page
      .getByRole("button", { name: "Close dialog", exact: true })
      .click();
    await expect(heading).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(heading).toBeVisible();
    await page.screenshot({ path: ".screens/create-key-390x844.png" });
    await page.setViewportSize({ width: 390, height: 360 });
    await page.getByLabel("Work Silicon key", { exact: true }).focus();
    const button = await page
      .getByRole("button", { name: "Continue to organization" })
      .boundingBox();
    assert(button && button.y + button.height <= 360, "Secret footer clipped");
    await page.screenshot({ path: ".screens/create-key-390x360.png" });
    let unloadPrompt = false;
    page.once("dialog", async (dialog) => {
      unloadPrompt = dialog.type() === "beforeunload";
      await dialog.accept();
    });
    await page.reload();
    assert(unloadPrompt, "STK screen did not guard unload");
    await page
      .getByRole("button", { name: "Create an org", exact: true })
      .first()
      .click();
    await page
      .getByRole("button", { name: "Resume creation", exact: true })
      .click();
    await expect(heading).toBeVisible();
    assert.deepEqual(
      requests[1],
      requests[0],
      "Recovery changed operation key/body",
    );
    await page
      .getByLabel("I have saved this key securely", { exact: true })
      .check();
    await page
      .getByRole("button", { name: "Continue to organization" })
      .click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    assert.equal(
      await page.evaluate(() =>
        sessionStorage.getItem(
          "organizations:pending-creation:silicon-creator",
        ),
      ),
      null,
    );
    assert.deepEqual(errors, []);
    await writeFile(
      "../.dev/acceptance-creation-handoff.json",
      JSON.stringify(
        {
          scope: "Real Chromium with synthetic Silicon creation response",
          checks: [
            "synchronous double-submit sends one request",
            "STK not persisted in browser storage",
            "copy control copies exact key",
            "close and Escape blocked until acknowledgment",
            "footer visible at390x844 and390x360",
            "beforeunload confirmation installed",
            "reload resumes same operation and displays key",
            "acknowledgment clears recovery request and navigates",
          ],
        },
        null,
        2,
      ) + "\n",
    );
    console.log("PASS Silicon creation handoff:8 checks");
    await context.close();
  } finally {
    await browser.close();
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
