/** Regression checks with intercepted fixture responses; no live mutations. */
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { chromium } from "@playwright/test";
import { emptySettings } from "../lib/types";
import { signIn } from "./fixture-session";

const base = process.env.SCREENS_BASE || "http://localhost:8661";
const owner = {
  uuid: "owner",
  id: "c:alex.studio",
  kind: "carbon",
  display_name: "Alex",
  org_id: "studio",
  owner: true,
  admin: false,
  manage_admins: false,
  settings: emptySettings,
  joined_at: 1793720000,
};
const silicon = {
  uuid: "silicon",
  id: "si:existing.studio",
  kind: "silicon",
  display_name: "Existing Silicon",
  org_id: "studio",
  owner: false,
  admin: false,
  manage_admins: false,
  settings: emptySettings,
  joined_at: 1793720000,
};
const recipient = {
  uuid: "00000000-0000-4000-8000-000000000002",
  id: "c:robin",
  kind: "carbon",
  account_name: "Robin",
  display_name: "Robin from Design",
  pfp_url: "/v1/contacts/photos/00000000-0000-4000-8000-000000000003",
  account_pfp_url: null,
  trust: 3,
  sent: 2,
  received: 1,
  last_invited_at: 1793720000,
};
const detail = {
  org: {
    org_id: "studio",
    name: "Northstar Studio",
    logo_url: null,
    settings: emptySettings,
    admin_team_permissions: {
      enabled: true,
      structure: true,
      members: true,
      admins: true,
      settings: true,
    },
  },
  members: [owner, silicon],
  teams: [
    {
      id: "design",
      name: "Design",
      description: "",
      members: ["owner"],
      admins: ["owner"],
      admin_team: false,
      settings: emptySettings,
    },
  ],
  invites: [],
  owner_offers: [],
  votes: [],
  capabilities: {
    owner: true,
    admin: true,
    manage_admins: true,
    team_admins: ["design"],
    team_structure: true,
    team_members: true,
    team_admins_manage: true,
    team_settings: true,
  },
};

async function main() {
  await mkdir(".screens", { recursive: true });
  const browser = await chromium.launch();
  const context = await browser.newContext({
    viewport: { width: 390, height: 844 },
    reducedMotion: "reduce",
  });
  await signIn(context, base);
  const page = await context.newPage();
  const actions: Record<string, unknown>[] = [];
  try {
    await page.route("**/api/orgs/**", async (route) => {
      const path = new URL(route.request().url()).pathname.replace(
        "/api/orgs",
        "",
      );
      // These fixtures have no live updates.
      if (path.endsWith("/events/tickets")) return route.abort();
      if (route.request().method() === "POST") {
        const body = route.request().postDataJSON() as Record<string, unknown>;
        actions.push(body);
        await route.fulfill({ json: { stk: "synthetic-local-test-stk" } });
      } else if (path === "/people" || path === "/contacts") {
        await route.fulfill({
          json: {
            items: [recipient],
            total: 1,
            next_offset: null,
            contacts_status: "connected",
            connected: true,
          },
        });
      } else if (path === "/people/resolve") {
        const id = new URL(route.request().url()).searchParams.get("id");
        await route.fulfill(
          id === recipient.id
            ? { json: recipient }
            : {
                status: 404,
                json: {
                  error: {
                    code: "not_found",
                    message: "No saved contact matches.",
                  },
                },
              },
        );
      } else if (path === recipient.pfp_url.slice("/v1".length)) {
        await route.fulfill({
          contentType: "image/png",
          body: Buffer.from(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l9sAAAAASUVORK5CYII=",
            "base64",
          ),
        });
      } else if (path === "/me") {
        await route.fulfill({
          json: { account: owner, organizations: [detail.org], invites: [] },
        });
      } else {
        await route.fulfill({ json: detail });
      }
    });
    await page.goto(`${base}/?org=studio&section=members`);
    await page
      .getByRole("button", { name: "Create Silicon", exact: true })
      .click();
    let dialog = page.getByRole("dialog");
    const displayName = dialog.getByLabel("Display name");
    await displayName.fill("Research Bot");
    assert.equal(
      await dialog.getByLabel("Work handle").inputValue(),
      "research_bot",
    );
    await dialog.getByLabel("Work handle").fill("custom_bot");
    await displayName.fill("Research Assistant");
    assert.equal(
      await dialog.getByLabel("Work handle").inputValue(),
      "custom_bot",
    );
    await dialog.getByRole("button", { name: "Continue" }).click();
    await dialog
      .getByRole("checkbox", { name: "Design", exact: true })
      .first()
      .check();
    await dialog.getByRole("button", { name: "Continue" }).click();
    await dialog.getByText("si:custom_bot.studio").waitFor();
    await dialog.getByRole("button", { name: "Back" }).click();
    assert.equal(
      await dialog
        .getByRole("checkbox", { name: "Design", exact: true })
        .first()
        .isChecked(),
      true,
    );
    await dialog.getByRole("button", { name: "Continue" }).click();
    await dialog
      .getByRole("button", { name: "Create Silicon", exact: true })
      .click();
    await dialog.getByText("Save this STK now").waitFor();
    assert.equal(actions.length, 1);
    assert.equal(actions[0]?.action, "silicon_create");
    assert.equal(actions[0]?.handle, "custom_bot");
    assert.deepEqual(actions[0]?.teams, ["design"]);
    await dialog.getByRole("button", { name: "Close dialog" }).click();
    await dialog.getByText(/select “I saved the STK”/).waitFor();
    assert.equal(
      await page.evaluate(
        () =>
          !window.dispatchEvent(
            new Event("beforeunload", { cancelable: true }),
          ),
      ),
      true,
    );
    await dialog.getByRole("button", { name: "I saved the STK" }).click();
    await dialog.waitFor({ state: "hidden" });

    await page.getByRole("link", { name: /Existing Silicon/ }).click();
    const rotate = page.getByRole("button", { name: "Rotate Silicon STK" });
    await rotate.click();
    dialog = page.getByRole("dialog");
    await dialog
      .getByText(/current STK will stop working immediately/)
      .waitFor();
    assert.equal(
      actions.length,
      1,
      "opening the confirmation must not rotate the credential",
    );
    await dialog.getByRole("button", { name: "Keep current STK" }).click();
    assert.equal(actions.length, 1);
    await rotate.click();
    await dialog
      .getByRole("button", { name: "Rotate and show new STK" })
      .click();
    await dialog.getByText("Save the new STK now").waitFor();
    assert.equal(actions.length, 2);
    assert.equal(actions[1]?.action, "silicon_rotate");
    await dialog.getByRole("button", { name: "Close dialog" }).click();
    await dialog.getByText(/select “I saved the STK”/).waitFor();
    await dialog.getByRole("button", { name: "I saved the STK" }).click();
    assert.equal(
      await page.evaluate(
        () =>
          !window.dispatchEvent(
            new Event("beforeunload", { cancelable: true }),
          ),
      ),
      false,
    );
    await dialog.waitFor({ state: "hidden" });
    await page.getByRole("link", { name: "Members", exact: true }).click();
    await page.setViewportSize({ width: 320, height: 480 });
    await page
      .getByRole("button", { name: "Invite Carbon", exact: true })
      .click();
    dialog = page.getByRole("dialog");
    const invitee = dialog.getByRole("combobox", { name: "Email or c:id" });
    await invitee.fill("rboin");
    await dialog.getByRole("option", { name: /Robin from Design/ }).waitFor();
    await invitee.press("ArrowDown");
    await invitee.press("Enter");
    assert.equal(await invitee.inputValue(), recipient.id);
    const privatePhoto = dialog.locator(
      'img[src*="/api/orgs/contacts/photos/"]',
    );
    await privatePhoto.waitFor();
    await page.waitForFunction(() => {
      const img = document.querySelector<HTMLImageElement>(
        '[role="dialog"] img[src*="/api/orgs/contacts/photos/"]',
      );
      return Boolean(img?.naturalWidth);
    });
    await dialog.getByRole("button", { name: "Continue" }).click();
    await dialog.getByRole("button", { name: "Continue" }).click();
    await dialog.getByText(recipient.display_name, { exact: true }).waitFor();
    await privatePhoto.waitFor();
    await dialog.getByRole("button", { name: "Back" }).click();
    await dialog.getByRole("button", { name: "Back" }).click();
    await invitee.fill("small-screen@example.test");
    await dialog.getByRole("button", { name: "Continue" }).click();
    await dialog.getByRole("button", { name: "Continue" }).click();
    const primary = dialog.getByRole("button", { name: "Send invitation" });
    await primary.waitFor();
    await page.waitForTimeout(250);
    const buttonBox = await primary.boundingBox();
    const dialogBox = await dialog.boundingBox();
    assert(
      buttonBox && dialogBox,
      "the review action and dialog must be visible",
    );
    assert(
      buttonBox.y >= dialogBox.y &&
        buttonBox.y + buttonBox.height <= dialogBox.y + dialogBox.height + 1 &&
        buttonBox.y + buttonBox.height <= 480,
      "the review action must remain visible on a compact screen",
    );
    await page.screenshot({ path: ".screens/invite-review-320x480.png" });
    const explanation = dialog.getByText(/The invitation will be emailed/);
    await explanation.scrollIntoViewIfNeeded();
    const explanationBox = await explanation.boundingBox();
    const footerBox = await primary.boundingBox();
    assert(
      explanationBox &&
        footerBox &&
        explanationBox.y + explanationBox.height <= footerBox.y,
      "the review text must scroll fully above the action row",
    );
    console.log(
      "PASS guided setup, keyboard recipient selection and profile photos, email fallback, review/back, explicit STK rotation, secret-loss guards and compact-screen action visibility",
    );
  } finally {
    await context.close();
    await browser.close();
  }
}
void main();
