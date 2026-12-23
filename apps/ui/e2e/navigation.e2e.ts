// In-app links must move within the running app: no document reload, and hash targets still land.
import type { Page } from "@playwright/test";
import { HUB, SECOND } from "./garden.ts";
import { expect, settled, test } from "./support.ts";

/** Marks this document. The mark is gone if anything reloads the page. */
const mark = (page: Page) => page.evaluate(() => Object.assign(window, { canopyDocument: "first" }));
const sameDocument = async (page: Page) =>
  expect(await page.evaluate(() => (window as { canopyDocument?: string }).canopyDocument)).toBe("first");

test("moving between the main screens never reloads the app", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto("/models");
  await settled(page);
  await mark(page);

  await page
    .getByRole("link", { name: /^Canopy.* home$/ })
    .first()
    .click();
  await expect(page).toHaveURL(/\/workspaces$/);
  await page.getByRole("link", { name: /waiting for your passkey/ }).click();
  await expect(page).toHaveURL(/\/settings\/approvals$/);
  await expect(page.getByRole("heading", { name: "Approvals", level: 1 })).toBeVisible();
  // Machines is a place of its own, reached from the main navigation at either width.
  await page
    .getByRole("link", { name: /^Machines/ })
    .locator("visible=true")
    .first()
    .click();
  await expect(page).toHaveURL(/\/machines$/);
  await expect(page.getByRole("heading", { name: "Machines", level: 1 })).toBeVisible();
  await page
    .getByRole("link", { name: /^Settings/ })
    .locator("visible=true")
    .first()
    .click();
  await page
    .getByRole("navigation", { name: "Settings sections" })
    .getByRole("link", { name: "Safety" })
    .click();
  await expect(page.getByRole("heading", { name: "Safety & account" })).toBeVisible();
  await sameDocument(page);
});

test("a workspace opens from its card without a reload", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto("/workspaces");
  await settled(page);
  await mark(page);
  await page.getByRole("link", { name: "shop" }).click();
  await expect(page).toHaveURL(new RegExp(`/workspaces/${HUB}/shop/setup$`));
  await expect(page.getByRole("heading", { name: "shop", level: 1 })).toBeVisible();
  await sameDocument(page);
});

test("a link to a machine opens that machine's details", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto(`/workspaces/${SECOND}/field-notes/setup`);
  await settled(page);
  await mark(page);
  await page.getByRole("link", { name: "Thaw this machine" }).first().click();
  await expect(page).toHaveURL(new RegExp(`/machines#machine-${SECOND}$`));
  await expect(page.getByRole("complementary", { name: "Machine details" })).toContainText("Pumpkin");
  await sameDocument(page);
});

test("a link to a section scrolls that section into view", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto(`/workspaces/${HUB}/shop/settings`);
  await settled(page);
  await mark(page);
  await page.getByRole("link", { name: "shared workspace SSH key" }).click();
  await expect(page).toHaveURL(/\/settings\/agent-defaults#ssh-key$/);
  await expect(page.locator("#ssh-key")).toBeInViewport();
  await sameDocument(page);
});

test("an old address still redirects inside the app", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto(`/workspaces/${HUB}/atlas-api/settings`);
  await settled(page);
  await mark(page);
  // Recovery links to the legacy /approvals address in places; it must resolve without a reload.
  await page.evaluate(() => {
    const link = Object.assign(document.createElement("a"), {
      href: "/approvals",
      textContent: "Legacy approvals",
    });
    document.querySelector("main")?.append(link);
  });
  await page.getByRole("link", { name: "Legacy approvals" }).click();
  await expect(page).toHaveURL(/\/settings\/approvals$/);
  await sameDocument(page);
});

test("links that leave the app, and the skip link, are left to the browser", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto("/workspaces");
  await settled(page);
  await mark(page);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#main-content$/);
  await expect(page.locator("#main-content")).toBeFocused();
  await sameDocument(page);
});

test("an address Canopy does not have says so and leads back to Workspaces", async ({ page, garden }) => {
  await garden.use("normal");
  for (const address of ["/nodes", "/updates"]) {
    await page.goto(address);
    await expect(page.getByRole("heading", { name: "Nothing at this address", level: 1 })).toBeVisible();
    // The screen is Canopy's own: the app's navigation is still around it.
    await expect(page.getByRole("link", { name: /^Canopy.* home$/ }).first()).toBeVisible();
  }
  await page.getByRole("link", { name: "Back to Workspaces" }).click();
  await expect(page).toHaveURL(/\/workspaces$/);
  await expect(page.getByRole("heading", { name: "Workspaces", level: 1 })).toBeVisible();
});

test("the address Machines used to have still opens it, without a reload", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto("/workspaces");
  await settled(page);
  await mark(page);
  // An old link, as a bookmark or a notification would carry it.
  await page.evaluate((href) => {
    const link = Object.assign(document.createElement("a"), { href, textContent: "old link" });
    document.querySelector("main")?.append(link);
  }, `/settings/machines#machine-${SECOND}`);
  await page.getByRole("link", { name: "old link" }).click();
  await expect(page).toHaveURL(new RegExp(`/machines#machine-${SECOND}$`));
  await expect(page.getByRole("complementary", { name: "Machine details" })).toContainText("Pumpkin");
  await sameDocument(page);
});

test("going back from a workspace returns to the same place on the list", async ({ page, garden }) => {
  await garden.use("many");
  await page.goto("/workspaces");
  await settled(page);
  // A workspace far down the list.
  const link = page.locator(".workspace-card a").last();
  await link.scrollIntoViewIfNeeded();
  const before = await page.evaluate(() => scrollY);
  expect(before).toBeGreaterThan(400);
  await link.click();
  await expect(page.getByRole("navigation", { name: "Breadcrumb" })).toBeVisible();
  await page.goBack();
  await expect(link).toBeVisible();
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(before - 150);
});
