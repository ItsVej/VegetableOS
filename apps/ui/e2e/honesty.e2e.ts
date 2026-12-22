// Canopy must say how old its knowledge is, say when it cannot reach the hub, and never show
// "unknown" as "healthy". Each test here failed before the change it guards.
import { HUB, SECOND } from "./garden.ts";
import { expect, settled, shot, test } from "./support.ts";

test("a hub that stops answering is reported, with the age of what is shown", async ({ page, garden }) => {
  await garden.use("normal");
  await page.clock.install();
  await page.goto("/workspaces");
  await settled(page);
  await expect(page.getByRole("heading", { name: "shop" })).toBeVisible();
  await expect(page.getByTestId("hub-link")).toHaveCount(0);

  // The hub accepts every request and never answers, as it did for three weeks.
  await garden.change({ hub: "hang" });
  // Run every timer on the way, as three real minutes would: the polls, then their timeouts.
  await page.clock.runFor("03:00");
  const link = page.getByTestId("hub-link");
  await expect(link).toContainText("Can’t reach your garden");
  await expect(link).toContainText(/3 min ago/);
  // What was known is still shown, but marked as old rather than live.
  await expect(page.locator("#main-content")).toHaveAttribute("data-hub", "stale");
  await expect(page.getByRole("heading", { name: "shop" })).toBeVisible();
  // Said once, not once per section.
  await expect(page.getByText(/unavailable/i)).toHaveCount(0);
  await expect(page.getByText(/stopped answering/)).toHaveCount(0);
  await shot(page, "hung--workspaces");

  // The hub is restarted: everything still waiting on it is dropped. Time stands still from here
  // so that it is the owner asking, not the next poll, that brings the garden back.
  await page.clock.pauseAt(await page.evaluate(() => Date.now() + 1000));
  await garden.change({ hub: "down" });
  await settled(page);
  await garden.change({ hub: "ok" });
  await expect(link).toBeVisible();
  await link.getByRole("button", { name: "Try again" }).click();
  await expect(link).toHaveCount(0);
  await expect(page.locator("#main-content")).not.toHaveAttribute("data-hub", "stale");
});

test("a proxy error page is not mistaken for the hub", async ({ page, garden }) => {
  await garden.use("normal");
  await page.clock.install();
  await page.goto("/workspaces");
  await settled(page);
  await garden.change({ hub: "bad-gateway" });
  await page.clock.fastForward("01:30");
  await expect(page.getByTestId("hub-link")).toContainText("Can’t reach your garden");
});

test("a hub that never answers does not leave the first screen loading forever", async ({ page, garden }) => {
  await garden.use("hung");
  await page.clock.install();
  await page.goto("/");
  await expect(page.getByText("Opening your garden…")).toBeVisible();
  await page.clock.fastForward("00:30");
  await expect(page.getByRole("alert")).toContainText("Couldn’t reach your garden");
  await shot(page, "hung--entry");
  await garden.change({ hub: "ok" });
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("heading", { name: "Workspaces" })).toBeVisible();
});

test("a machine that stopped reporting shows when it last did, not its old gauges", async ({
  page,
  garden,
}) => {
  await garden.use("stale");
  await page.goto("/settings/machines");
  await settled(page);
  const quiet = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Pumpkin" }) });
  await expect(quiet).toContainText("Offline");
  await expect(quiet).toContainText(/Last report 3 weeks ago/);
  await expect(quiet).not.toContainText("CPU");
  // The hub itself is reporting, so its gauges stay.
  const hub = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Carrot" }) });
  await expect(hub).toContainText("CPU");
  await shot(page, "stale--machines-honest");
});

test("old readings from a machine that still answers are dated", async ({ page, garden }) => {
  await garden.use("normal");
  // Monitoring stalled an hour ago although the machine is otherwise reachable.
  await garden.change({ machine: { [SECOND]: { readingsAgo: 3600 } } });
  await page.goto("/settings/machines");
  await settled(page);
  const card = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Pumpkin" }) });
  await expect(card).toContainText(/No readings for 1 hour/);
  await expect(card).not.toContainText("CPU: ");
});

test("health that has not loaded is not reported as healthy", async ({ page, garden }) => {
  await garden.use("normal");
  await garden.change({ hub: "hang", only: "/metrics" });
  await page.goto(`/settings/machines#machine-${HUB}`);
  const details = page.getByRole("complementary", { name: "Machine details" });
  await expect(details).toBeVisible();
  await expect(details.getByText("No issues reported.")).toHaveCount(0);
  await expect(details.getByText("Checking this machine…")).toBeVisible();
});

test("a machine that stops answering keeps its last known workspaces, dated", async ({ page, garden }) => {
  await garden.use("normal");
  await page.clock.install();
  await page.goto("/workspaces");
  await settled(page);
  await garden.change({ machine: { [SECOND]: { seenAgo: 600 } } });
  await page.clock.fastForward("01:10");
  const section = page.getByRole("region", { name: "Pumpkin" });
  await expect(section).toContainText(/Pumpkin stopped answering/);
  await expect(section).toContainText(/last known/i);
  await expect(section.getByRole("heading", { name: "field-notes" })).toBeVisible();
});

test("a machine too small for a workspace pool says so instead of showing an empty gauge", async ({
  page,
  garden,
}) => {
  await garden.use("normal");
  await garden.change({ machine: { [SECOND]: { gauges: { cpu_percent: 9, memory_percent: 30 } } } });
  await page.goto("/settings/machines");
  await settled(page);
  const card = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Pumpkin" }) });
  await expect(card).toContainText("No room for workspaces on this machine");
  await expect(card).toContainText("CPU: 9%");
  await expect(card).not.toContainText("Disk");
});
