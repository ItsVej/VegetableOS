// A workspace start can take minutes. Canopy follows it from what the hub reports, so leaving,
// reloading, or a proxy giving up on the request never loses it.
import { HUB } from "./garden.ts";
import { expect, settled, shot, test } from "./support.ts";

test("a start in progress survives a reload and moving between screens", async ({ page, garden }) => {
  await garden.use("normal");
  await garden.change({ startSeconds: 600 });
  await page.goto("/workspaces");
  await settled(page);
  await page.getByRole("button", { name: "Start workspace atlas-api" }).click();
  const starting = page.getByRole("button", { name: "Starting workspace atlas-api" });
  await expect(starting).toBeDisabled();

  await page.reload();
  await expect(starting).toBeDisabled();
  const card = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "atlas-api" }) });
  await expect(card).toContainText("Starting…");
  await expect(card).not.toContainText("Stopped");
  await shot(page, "starting--workspaces");

  // The workspace's own page tells the same story.
  await card.getByRole("link", { name: "atlas-api" }).click();
  await expect(page.getByRole("heading", { name: "atlas-api", level: 1 })).toBeVisible();
  await expect(page.getByRole("button", { name: "Starting workspace atlas-api" })).toBeDisabled();
  await expect(page.locator(".workspace-header")).toContainText("Starting…");
  await expect(page.getByText("This workspace is starting.")).toBeVisible();
  await expect(page.getByText("This workspace is stopped.")).toHaveCount(0);
  await shot(page, "starting--workspace");

  // The machine finishes. The page follows without being asked.
  await garden.change({ starting: {} });
  await expect(page.locator(".workspace-header")).toContainText("Running");
  await expect(page.getByRole("button", { name: /Starting workspace/ })).toHaveCount(0);
});

test("a start that outlasts the proxy is still followed to its end", async ({ page, garden }) => {
  await garden.use("normal");
  await garden.change({ startSeconds: 600, proxySeconds: 1 });
  await page.goto(`/workspaces/${HUB}/atlas-api/setup`);
  await settled(page);
  await page.getByRole("button", { name: "Start workspace atlas-api" }).click();
  // The proxy answers 524 after a second. The hub still reports the start, so Canopy keeps waiting.
  await page.waitForResponse((response) => response.status() === 524);
  await expect(page.getByRole("button", { name: "Starting workspace atlas-api" })).toBeDisabled();
  await expect(page.getByText(/result unknown/i)).toHaveCount(0);
  await expect(page.getByTestId("hub-link")).toHaveCount(0);

  await garden.change({ starting: {} });
  await expect(page.locator(".workspace-header")).toContainText("Running");
  await expect(page.getByRole("status").filter({ hasText: "Workspace atlas-api started." })).toBeVisible();
});

test("a start that ends without the workspace running says so", async ({ page, garden }) => {
  await garden.use("normal");
  await garden.change({ startSeconds: 600, proxySeconds: 1 });
  await page.goto(`/workspaces/${HUB}/atlas-api/setup`);
  await settled(page);
  await page.getByRole("button", { name: "Start workspace atlas-api" }).click();
  await page.waitForResponse((response) => response.status() === 524);
  // The machine gave up: the start is no longer listed and the workspace is still stopped.
  await garden.change({ starting: {}, failStarts: true });
  await expect(page.getByRole("alert").filter({ hasText: "atlas-api did not start" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Start workspace atlas-api" })).toBeEnabled();
});

test("starting from a card says what happened and keeps the keyboard's place", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto("/workspaces");
  await settled(page);
  const card = page.getByRole("listitem").filter({ has: page.getByRole("link", { name: "atlas-api" }) });
  const start = card.getByRole("button", { name: "Start workspace atlas-api" });
  await start.focus();
  await page.keyboard.press("Enter");
  // The button goes when the workspace runs. A screen reader still hears why, and the keyboard
  // is on the workspace's own link instead of nowhere.
  await expect(card.getByRole("status")).toHaveText("Workspace atlas-api started.");
  await expect(card.getByRole("button", { name: /Start/ })).toHaveCount(0);
  await expect(card.getByRole("link", { name: "atlas-api" })).toBeFocused();
});
