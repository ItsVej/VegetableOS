// A new owner goes from an empty garden to an agent at work without reading the docs.
import { expect, settled, shot, test } from "./support.ts";

test("an empty garden leads the owner through the first steps", async ({ page, garden }) => {
  await garden.use("empty");
  await page.goto("/");
  await settled(page);
  const guide = page.getByRole("region", { name: "Three steps to your first agent" });
  await expect(guide).toBeVisible();
  const steps = guide.getByRole("listitem");
  await expect(steps).toHaveCount(3);
  await expect(steps.nth(0)).toHaveAttribute("data-step", "active");
  await shot(page, "first-run--1-connect");

  // Step one goes to Models, without reloading the app.
  await guide.getByRole("link", { name: "Connect an account" }).click();
  await expect(page.getByRole("heading", { name: "Models", level: 1 })).toBeVisible();
  // The provider's own sign-in happens elsewhere; the fixture stands in for its result.
  await garden.change({ accounts: [{ provider: "codex", name: "garden-plan", health: "ok" }] });
  await page.getByRole("link", { name: "Workspaces" }).first().click();
  await expect(steps.nth(0)).toHaveAttribute("data-step", "done");
  await expect(steps.nth(1)).toHaveAttribute("data-step", "active");
  await shot(page, "first-run--2-create");

  // Step two opens the create form on the hub.
  await guide.getByRole("button", { name: "New workspace" }).click();
  await expect(page.getByRole("heading", { name: /New workspace/ })).toBeVisible();
  await shot(page, "first-run--3-form");
  await page.getByLabel("Workspace name").fill("first-project");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await shot(page, "first-run--4-created");
  // The way onward has to be readable. This link was green on green, which axe passes over:
  // it reports identical colours as "incomplete", not as a violation.
  const [ink, ground] = await page
    .getByRole("link", { name: "Open first-project" })
    .evaluate((link) => [getComputedStyle(link).color, getComputedStyle(link).backgroundColor]);
  expect(ink, "link text on its own background").not.toBe(ground);

  // Step three carries on from the workspace's own page: start it, then follow its steps.
  await page.getByRole("link", { name: "Open first-project" }).click();
  await expect(page.getByRole("heading", { name: "first-project", level: 1 })).toBeVisible();
  await page.getByRole("button", { name: "Start workspace first-project" }).click();
  await expect(page.locator(".workspace-header")).toContainText("Running");
  await expect(page.getByRole("heading", { name: "Sign in to T3" })).toBeVisible();
  await shot(page, "first-run--5-workspace");

  // The run ends with one quiet suggestion: turn on notifications. It can be waved away.
  const suggestion = page.getByText(/a notification on your phone is the only way you will hear/);
  await expect(suggestion).toBeVisible();
  await page.getByRole("button", { name: "Not now" }).click();
  await expect(suggestion).toHaveCount(0);
});

test("the guide gives way once anything has been created", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto("/workspaces");
  await settled(page);
  await expect(page.getByRole("heading", { name: "shop" })).toBeVisible();
  await expect(page.getByText("Three steps to your first agent")).toHaveCount(0);
});
