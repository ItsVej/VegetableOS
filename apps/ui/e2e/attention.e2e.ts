// Quiet when all is well, clear when something needs the owner: at every width.
import { expect, settled, shot, test } from "./support.ts";

test("a frosted or offline machine says so on the workspaces screen", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto("/workspaces");
  await settled(page);
  const frosted = page.getByRole("region", { name: "Pumpkin" });
  // The machine says it, and so does its workspace: nothing is running on a frosted machine.
  await expect(frosted.getByText("Frosted", { exact: true })).toHaveCount(2);
  await expect(frosted.getByText("Running", { exact: true })).toHaveCount(0);
  await expect(frosted.getByRole("link", { name: "Thaw Pumpkin" })).toBeVisible();
  const offline = page.getByRole("region", { name: "Garlic" });
  await expect(offline.getByText("Offline", { exact: true })).toBeVisible();
  await expect(offline).toContainText("Last report 3 days ago");
  await shot(page, "attention--workspaces-states");
});

test("a healthy garden raises no warnings", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto("/workspaces");
  await settled(page);
  // A workspace that has a whole machine is a fact about a button, not a problem.
  const whole = page.getByRole("region", { name: "Pumpkin" });
  await expect(whole).toContainText("field-notes has this whole machine.");
  await expect(whole).not.toContainText(/interrupted|partial state/);
  await expect(page.getByText(/Frosted|Offline/)).toHaveCount(0);
});

test("a machine with no workspaces offers one way to create the first", async ({ page, garden }) => {
  await garden.use("empty");
  await page.goto("/workspaces");
  await settled(page);
  const machine = page.getByRole("region", { name: "Carrot" });
  await expect(machine.getByRole("button", { name: /New workspace|Create a workspace/ })).toHaveCount(1);
});
