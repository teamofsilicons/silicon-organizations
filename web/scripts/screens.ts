/** Visual-only fixture matrix. Live acceptance is recorded separately by the root test stack. */
import { chromium } from "@playwright/test";
import { mkdir, writeFile } from "node:fs/promises";
import { emptySettings, type OrgDetail } from "../lib/types";
import { signIn } from "./fixture-session";
const base = process.env.SCREENS_BASE || "http://localhost:8661";
const fixture: OrgDetail = {
  org: {
    org_id: "studio",
    name: "Northstar Studio",
    logo_url: null,
    created_at: 1793720000,
    version: 1,
    settings: { ...emptySettings, mode: "only", apps: ["write", "calc"] },
    admin_team_permissions: {
      enabled: true,
      structure: true,
      members: true,
      admins: true,
      settings: true,
    },
  },
  members: [
    {
      uuid: "owner",
      id: "c:alex.studio",
      kind: "carbon",
      display_name: "Alex Morgan",
      org_id: "studio",
      owner: true,
      admin: false,
      manage_admins: false,
      settings: emptySettings,
      joined_at: 1793720000,
    },
    {
      uuid: "designer",
      id: "c:maya.studio",
      kind: "carbon",
      display_name: "Maya Chen",
      org_id: "studio",
      owner: false,
      admin: false,
      manage_admins: false,
      settings: emptySettings,
      joined_at: 1793720000,
    },
    {
      uuid: "silicon",
      id: "si:research.studio",
      kind: "silicon",
      display_name: "Research Assistant",
      org_id: "studio",
      owner: false,
      admin: false,
      manage_admins: false,
      settings: emptySettings,
      joined_at: 1793720000,
    },
  ],
  teams: [
    {
      id: "design",
      name: "Design",
      description: "Ideas, prototypes and the work that brings them to life.",
      members: ["owner", "designer"],
      admins: ["owner"],
      admin_team: false,
      settings: emptySettings,
    },
    {
      id: "operations",
      name: "Operations",
      description: "Keep the studio running.",
      members: ["designer"],
      admins: ["designer"],
      admin_team: true,
      settings: emptySettings,
    },
  ],
  invites: [
    {
      id: "invite",
      target: "sam@northstar.example",
      handle: "sam",
      teams: ["design"],
      team_admins: [],
      admin: false,
      manage_admins: false,
      settings: emptySettings,
      invited_by: "owner",
      created_at: 1793720000,
      expires_at: 1794929600,
      status: "pending",
    },
  ],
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
  const findings: string[] = [];
  try {
    for (const width of [1440, 390]) {
      let personalView = false;
      const context = await browser.newContext({
        viewport: { width, height: width === 390 ? 844 : 1000 },
        locale: "en-US",
        timezoneId: "Asia/Kolkata",
      });
      await signIn(context, base);
      const page = await context.newPage();
      page.setDefaultTimeout(10000);
      page.on("pageerror", (e) => findings.push(e.message));
      await page.route("**/api/orgs/**", async (route) => {
        const path = new URL(route.request().url()).pathname.replace(
          "/api/orgs",
          "",
        );
        let data: unknown;
        // These fixtures have no live updates.
        if (path.endsWith("/events/tickets")) return route.abort();
        if (route.request().method() !== "GET")
          throw new Error("Visual fixture must never submit a mutation");
        if (path === "/me")
          data = {
            account: personalView
              ? {
                  uuid: "personal",
                  id: "c:alex",
                  kind: "carbon",
                  display_name: "Alex Morgan",
                }
              : fixture.members[0],
            organizations: [fixture.org],
            invites: [],
          };
        else if (path === "/orgs/studio") data = fixture;
        else if (path.startsWith("/orgs/availability/"))
          data = { available: true };
        else if (path === "/invites/invite")
          data = {
            id: "invite",
            org_id: "studio",
            org_name: "Northstar Studio",
            logo_url: null,
            handle: "sam",
            status: "pending",
            expires_at: 1994929600,
            acceptance_url: "http://localhost:8650/work-invitations/visual",
            linking_notice: null,
            can_accept: false,
          };
        else if (path.endsWith("/logs"))
          data = {
            events: [
              {
                id: "log1",
                kind: "team.member_added",
                actor: "owner",
                member: "designer",
                team: "design",
                occurred_at: 1793720000,
                data: { team: "Design" },
              },
            ],
            next_cursor: 1,
            has_more: false,
          };
        else if (path === "/apps")
          data = { items: [{ app_id: "write", name: "Silicon Write" }] };
        else if (path === "/people" || path === "/contacts")
          data = { items: [], total: 0, next_offset: null };
        else if (path === "/contacts/connection") data = { connected: true };
        else if (path === "/people/resolve")
          return route.fulfill({
            status: 404,
            json: { error: { code: "not_found", message: "No match." } },
          });
        else data = {};
        await route.fulfill({ json: data });
      });
      await page.goto(`${base}/?org=studio`);
      await page
        .getByRole("heading", { name: "Northstar Studio", exact: true })
        .waitFor();
      await page.evaluate(() => document.fonts.ready);
      const selectSection = async (label: string) => {
        if (width < 900) {
          await page.getByRole("button", { name: "Menu" }).click();
          await page.getByRole("button", { name: "Expand sheet" }).click();
          const navigation = page
            .getByRole("dialog")
            .getByRole("navigation", { name: "Organization navigation" });
          await navigation
            .getByRole("link", { name: label, exact: true })
            .click();
          await page.getByRole("dialog").waitFor({ state: "hidden" });
        } else {
          await page
            .getByRole("navigation", { name: "Organization navigation" })
            .getByRole("link", { name: label, exact: true })
            .click();
        }
      };
      for (const [name, nav] of [
        ["overview", null],
        ["members", "Members"],
        ["teams", "Teams"],
        ["governance", "Owners & votes"],
        ["access", "App access"],
        ["logs", "Activity log"],
        ["settings", "Settings"],
      ] as const) {
        if (nav) await selectSection(nav);
        await page.waitForTimeout(300);
        await page.screenshot({
          path: `.screens/${name}-${width}.png`,
          fullPage: true,
        });
        const overflow = await page.evaluate(
          () => document.documentElement.scrollWidth > window.innerWidth + 1,
        );
        if (overflow)
          findings.push(`${name}/${width}: horizontal page overflow`);
      }
      await selectSection("Members");
      await page.reload();
      await page
        .getByRole("heading", { name: "Members", exact: true })
        .waitFor();
      await page
        .getByRole("button", { name: "Invite Carbon", exact: true })
        .click();
      await page
        .getByRole("dialog")
        .getByLabel("Email or c:id")
        .fill("new-carbon@studio.example");
      const handle = await page
        .getByRole("dialog")
        .getByLabel("Work handle", { exact: true })
        .inputValue();
      if (handle !== "new-carbon")
        findings.push(`Invite suggestion mismatch: ${handle}`);
      await page.waitForTimeout(700);
      await page.screenshot({
        path: `.screens/invite-details-${width}.png`,
        fullPage: false,
      });
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Continue" })
        .click();
      await page
        .getByRole("dialog")
        .getByRole("checkbox", { name: "Design", exact: true })
        .first()
        .check();
      await page.waitForTimeout(350);
      await page.screenshot({
        path: `.screens/invite-access-${width}.png`,
      });
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Continue" })
        .click();
      await page
        .getByRole("dialog")
        .getByText("new-carbon@studio.example")
        .waitFor();
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Send invitation" })
        .waitFor();
      await page.waitForTimeout(350);
      await page.screenshot({
        path: `.screens/invite-review-${width}.png`,
      });
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Back" })
        .click();
      if (
        !(await page
          .getByRole("dialog")
          .getByRole("checkbox", { name: "Design", exact: true })
          .first()
          .isChecked())
      )
        findings.push(`Invite/${width}: Back lost team selection`);
      await page.getByRole("button", { name: "Close dialog" }).click();
      await page.getByRole("dialog").waitFor({ state: "hidden" });
      await page.getByRole("link", { name: /Research Assistant/ }).click();
      await page.getByLabel("Silicon display name").scrollIntoViewIfNeeded();
      await page.waitForTimeout(700);
      await page.screenshot({
        path: `.screens/silicon-profile-${width}.png`,
        fullPage: false,
      });
      await page.getByLabel("Personal Silicon ID").scrollIntoViewIfNeeded();
      await page.waitForTimeout(300);
      await page.screenshot({
        path: `.screens/silicon-link-${width}.png`,
        fullPage: false,
      });
      if (
        await page.evaluate(
          () => document.documentElement.scrollWidth > window.innerWidth + 1,
        )
      )
        findings.push(`Silicon page/${width}: horizontal overflow`);
      await page.goto(`${base}/invites/invite`);
      await page
        .getByRole("heading", { name: "Join Northstar Studio" })
        .waitFor();
      await page
        .getByText("Use the invited account", { exact: true })
        .waitFor();
      if (
        await page
          .getByRole("button", { name: "Accept invitation", exact: true })
          .count()
      )
        findings.push(
          `Mismatched invitation/${width}: acceptance should be hidden`,
        );
      const switchHref = await page
        .getByRole("link", { name: "Switch to the invited account →" })
        .getAttribute("href");
      if (
        !switchHref?.includes("switch=1") ||
        !switchHref.includes("return_to=")
      )
        findings.push(
          "Invitation switch must force fresh sign-in and retain the invitation",
        );
      await page.screenshot({
        path: `.screens/invitation-account-switch-${width}.png`,
        fullPage: true,
      });
      personalView = true;
      await page.goto(`${base}/?section=contacts`);
      await page
        .getByRole("heading", { name: "Saved contacts", exact: true })
        .waitFor();
      await page.waitForTimeout(300);
      await page.screenshot({ path: `.screens/contacts-${width}.png` });
      await page.goto(`${base}/`);
      await page
        .getByRole("heading", { name: "Your organizations", exact: true })
        .waitFor();
      await page.waitForTimeout(300);
      await page.screenshot({ path: `.screens/home-${width}.png` });
      await page
        .getByRole("button", { name: "Create an org", exact: true })
        .first()
        .click();
      await page.getByLabel("Organization name").fill("Test Studio");
      await page.waitForTimeout(350);
      await page.screenshot({
        path: `.screens/create-organization-${width}.png`,
      });
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Continue" })
        .click();
      await page.getByText("test-studio is available").waitFor();
      await page.waitForTimeout(350);
      await page.screenshot({
        path: `.screens/create-work-account-${width}.png`,
      });
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Continue" })
        .click();
      await page
        .getByRole("dialog")
        .getByText("test-studio · permanent")
        .waitFor();
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Create organization" })
        .waitFor();
      await page.waitForTimeout(350);
      await page.screenshot({
        path: `.screens/create-review-${width}.png`,
      });
      await page
        .getByRole("dialog")
        .getByRole("button", { name: "Back" })
        .click();
      if (
        (await page.getByLabel("Organization ID").inputValue()) !==
        "test-studio"
      )
        findings.push(`Create/${width}: Back lost the organization ID`);
      await context.close();
    }
  } finally {
    await browser.close();
  }
  await writeFile(
    ".screens/report.json",
    JSON.stringify(
      {
        kind: "visual fixture verification",
        widths: [1440, 390],
        screens: 36,
        findings,
      },
      null,
      2,
    ),
  );
  if (findings.length) throw new Error(findings.join("\n"));
  console.log(
    "36 screenshots: desktop and mobile. No page errors or horizontal overflow; guided forms retain state and account-switch guidance passed.",
  );
}
void main();
