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

  // The way onward has to be readable. A link like this was once green on green, which axe
  // passes over: it reports identical colours as "incomplete", not as a violation.
  const [ink, ground] = await guide
    .getByRole("link", { name: "Connect an account" })
    .evaluate((link) => [getComputedStyle(link).color, getComputedStyle(link).backgroundColor]);
  expect(ink, "link text on its own background").not.toBe(ground);

  // Step one goes to Models, without reloading the app.
  await guide.getByRole("link", { name: "Connect an account" }).click();
  await expect(page.getByRole("heading", { name: "Models", level: 1 })).toBeVisible();
  // The provider's own sign-in and the owner's passkey happen elsewhere; the fixture stands in
  // for their result.
  await garden.change({
    accounts: [{ provider: "codex", name: "garden-plan", health: "ok" }],
    modelsOn: true,
  });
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

  // Creating it lands on the workspace's own page, which carries on with step three: start it,
  // then follow its steps.
  await expect(page.getByRole("heading", { name: "first-project", level: 1 })).toBeVisible();
  await expect(page.getByText("This workspace is stopped.")).toBeVisible();
  await shot(page, "first-run--4-created");
  await page.getByRole("button", { name: "Start workspace first-project" }).click();
  await expect(page.locator(".workspace-header")).toContainText("Running");
  await expect(page.getByRole("heading", { name: "Sign in to T3" })).toBeVisible();
  await shot(page, "first-run--5-workspace");

  // The run ends with one quiet suggestion: turn on notifications. It can be waved away.
  const suggestion = page.getByText("Get a notification if your hub stops answering.");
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

test("an owner whose only subscription is Claude can finish the first step", async ({ page, garden }) => {
  await garden.use("empty");
  // Signed in to Claude, as the provider's own page leaves it: an account, and models still off.
  await garden.change({ accounts: [{ provider: "claude", name: "garden-claude", health: "ok" }] });
  await page.goto("/models");
  await settled(page);
  const accounts = page.getByRole("region", { name: "Connected accounts" });
  await expect(accounts.getByText("garden-claude")).toBeVisible();
  await accounts.getByRole("button", { name: "Turn on models" }).click();
  await expect(accounts.getByText("Waiting for your approval.")).toBeVisible();
  await shot(page, "first-run--claude-only");
  // The request is the same one ChatGPT's button makes, and waits in Approvals.
  expect((await garden.inspect()).world.approvals.map((row) => row.canonical.operation.kind)).toEqual([
    "model-route",
  ]);
  await accounts.getByRole("link", { name: "Review in Approvals" }).click();
  await expect(page.getByRole("heading", { name: "Approvals", level: 1 })).toBeVisible();
  // The passkey is the owner's to give; the fixture stands in for the approved request.
  await garden.change({ modelsOn: true, approvals: [] });
  await page.getByRole("link", { name: "Workspaces" }).first().click();
  const steps = page.getByRole("region", { name: "Three steps to your first agent" }).getByRole("listitem");
  await expect(steps.nth(0)).toHaveAttribute("data-step", "done");
  await expect(steps.nth(1)).toHaveAttribute("data-step", "active");
});
