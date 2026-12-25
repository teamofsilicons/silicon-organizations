/** Compact-view creation footer, scrolling and keyboard acceptance with synthetic API data. */
import { chromium, expect } from "@playwright/test";
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { signIn } from "./fixture-session";
const base = process.env.SCREENS_BASE || "http://localhost:8661";
async function main() {
  await mkdir(".screens", { recursive: true });
  await mkdir("../.dev", { recursive: true });
  const browser = await chromium.launch();
  const checks: Record<string, unknown>[] = [];
  try {
    for (const [width, height] of [
      [390, 844],
      [390, 568],
      [320, 480],
      [390, 360],
    ]) {
      const context = await browser.newContext({
        viewport: { width, height },
        colorScheme: "light",
      });
      await signIn(context, base);
      const page = await context.newPage();
      await page.route("**/api/orgs/**", async (route) => {
        const path = new URL(route.request().url()).pathname;
        assert.equal(route.request().method(), "GET");
        await route.fulfill({
          json: path.endsWith("/me")
            ? {
                account: {
                  uuid: "layout-carbon",
                  id: "c:layout",
                  kind: "carbon",
                  display_name: "Layout Fixture",
                },
                organizations: [],
                invites: [],
              }
            : path.includes("/availability/")
              ? { available: true }
              : {},
        });
      });
      await page.goto(base);
      await page
        .getByRole("button", { name: "Create an org", exact: true })
        .first()
        .click();
      const dialog = page.getByRole("dialog");
      const visible = async (label: string) => {
        const box = await dialog
          .getByRole("button", { name: label, exact: true })
          .boundingBox();
        const d = await dialog.boundingBox();
        assert(box && d);
        assert(
          box.y >= d.y &&
            box.y + box.height <= d.y + d.height + 1 &&
            box.y + box.height <= height,
          `${width}x${height} ${label} clipped`,
        );
        assert(
          box.x >= d.x && box.x + box.width <= d.x + d.width + 1,
          `${label} horizontally clipped`,
        );
        const separated = await dialog.evaluate((el) => {
          const content = el
            .querySelector('form > [class*="content"]')!
            .getBoundingClientRect();
          const footer = el
            .querySelector('form > [class*="content"]')!
            .parentElement!.lastElementChild!.getBoundingClientRect();
          return content.bottom <= footer.top + 1;
        });
        assert(separated, "Content overlaps footer");
      };
      await visible("Continue");
      await page
        .getByLabel("Organization name", { exact: true })
        .fill("Northstar Research Studio");
      await dialog
        .getByRole("button", { name: "Continue", exact: true })
        .click();
      await expect(
        dialog.getByRole("button", { name: "Continue", exact: true }),
      ).toBeEnabled();
      await visible("Continue");
      await page.getByLabel("Organization ID", { exact: true }).focus();
      assert(
        await page
          .getByLabel("Organization ID", { exact: true })
          .evaluate((el) => {
            const b = el.getBoundingClientRect();
            const c = el
              .closest('form > [class*="content"]')!
              .getBoundingClientRect();
            return b.top >= c.top - 1 && b.bottom <= c.bottom + 1;
          }),
        "Focused identifier clipped",
      );
      await dialog
        .getByRole("button", { name: "Continue", exact: true })
        .click();
      await expect(
        dialog.getByRole("heading", {
          name: "Ready to bring your team together?",
        }),
      ).toBeVisible();
      await visible("Create organization");
      await page.screenshot({
        path: `.screens/create-footer-${width}x${height}.png`,
      });
      for (let i = 0; i < 6; i++) {
        await page.keyboard.press("Tab");
        if (
          await dialog
            .getByRole("button", { name: "Create organization", exact: true })
            .evaluate((el) => el === document.activeElement)
        )
          break;
      }
      await expect(
        dialog.getByRole("button", {
          name: "Create organization",
          exact: true,
        }),
      ).toBeFocused();
      await visible("Create organization");
      const content = dialog.locator('form > [class*="content"]');
      await content.evaluate((el) => el.scrollTo({ top: el.scrollHeight }));
      assert(
        await content.evaluate((el) => {
          const last = el.lastElementChild?.getBoundingClientRect();
          const r = el.getBoundingClientRect();
          return !last || last.bottom <= r.bottom + 1;
        }),
        "Last content unreachable",
      );
      await visible("Create organization");
      checks.push({
        width,
        height,
        footerVisible: true,
        keyboardFocus: true,
        noOverlap: true,
        lastContentReachable: true,
      });
      console.log("PASS layout", width, height);
      await context.close();
    }
    await writeFile(
      "../.dev/acceptance-creation-footer.json",
      JSON.stringify({ checks }, null, 2) + "\n",
    );
  } finally {
    await browser.close();
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
