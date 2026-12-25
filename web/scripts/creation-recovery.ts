/** Browser interaction acceptance for uncertain creation responses, with synthetic API replies. */
import { chromium, expect } from "@playwright/test";
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { signIn } from "./fixture-session";
const base = process.env.SCREENS_BASE || "http://localhost:8661";
async function main() {
  const browser = await chromium.launch();
  const checks: string[] = [];
  try {
    for (const scenario of [
      { code: 503, status: "pending", keep: true },
      { code: 503, status: "none", keep: true },
      { code: 403, status: "pending", keep: true },
      { code: 409, status: "none", keep: false },
    ]) {
      const context = await browser.newContext();
      await signIn(context, base);
      const page = await context.newPage();
      const requests: { key: string; body: unknown }[] = [];
      const errors: string[] = [];
      page.on("pageerror", (error) => errors.push(error.message));
      let resume = false;
      await page.route("**/api/orgs/**", async (route) => {
        const path = new URL(route.request().url()).pathname.replace(
          "/api/orgs",
          "",
        );
        let data: unknown = {};
        let status = 200;
        if (path === "/me")
          data = {
            account: {
              uuid: "synthetic-recovery",
              id: "c:recovery",
              kind: "carbon",
              display_name: "Recovery Fixture",
            },
            organizations: [],
            invites: [],
          };
        else if (path.startsWith("/orgs/availability/"))
          data = { available: true };
        else if (path === "/creations/status")
          data = {
            status: scenario.status,
            ...(scenario.status === "pending"
              ? { org_id: "recovery-studio" }
              : {}),
          };
        else if (path === "/orgs" && route.request().method() === "POST") {
          requests.push({
            key: route.request().headers()["idempotency-key"],
            body: route.request().postDataJSON(),
          });
          status = resume ? 200 : scenario.code;
          data = resume
            ? { org_id: "recovery-studio" }
            : {
                error: {
                  code: "synthetic_error",
                  message: "Synthetic interrupted response",
                },
              };
        } else if (path === "/orgs/recovery-studio") {
          status = 403;
          data = {
            error: {
              code: "work_account_required",
              message: "Switch to the new work account",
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
        .fill("Recovery Studio");
      await page.getByRole("button", { name: "Continue", exact: true }).click();
      await expect(
        page.getByRole("button", { name: "Continue", exact: true }),
      ).toBeEnabled();
      await page.getByRole("button", { name: "Continue", exact: true }).click();
      await page
        .getByRole("button", { name: "Create organization", exact: true })
        .click();
      await expect(
        page.getByText("Synthetic interrupted response", { exact: false }),
      ).toBeVisible();
      const saved = await page.evaluate(() =>
        sessionStorage.getItem(
          "organizations:pending-creation:synthetic-recovery",
        ),
      );
      assert.equal(!!saved, scenario.keep);
      if (scenario.keep) {
        await page.getByRole("button", { name: "Close for now" }).click();
        await page.reload();
        await page
          .getByRole("button", { name: "Create an org", exact: true })
          .first()
          .click();
        await expect(
          page.getByRole("heading", {
            name: "Finish setting up your organization",
          }),
        ).toBeVisible();
        await expect(
          page.getByRole("button", { name: "Back", exact: true }),
        ).toHaveCount(0);
        resume = true;
        await page
          .getByRole("button", { name: "Resume creation", exact: true })
          .click();
        await expect(page.getByRole("dialog")).toHaveCount(0);
        assert.deepEqual(requests[1], requests[0]);
        assert.equal(
          await page.evaluate(() =>
            sessionStorage.getItem(
              "organizations:pending-creation:synthetic-recovery",
            ),
          ),
          null,
        );
      } else {
        await expect(
          page.getByRole("button", { name: "Back", exact: true }),
        ).toBeVisible();
      }
      assert.deepEqual(errors, []);
      checks.push(
        `${scenario.code}/${scenario.status}: ${scenario.keep ? "retains details/key across close/reload and resumes exactly once" : "clears only server-confirmed unreserved failure"}`,
      );
      console.log("PASS", checks.at(-1));
      await context.close();
    }
    await mkdir("../.dev", { recursive: true });
    await writeFile(
      "../.dev/acceptance-creation-recovery-ui.json",
      JSON.stringify(
        {
          scope:
            "Real browser interaction with controlled synthetic API errors",
          checks,
        },
        null,
        2,
      ) + "\n",
    );
  } finally {
    await browser.close();
  }
}
main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
