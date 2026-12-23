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
  // "Running" is the last thing heard, not what is known: its dot neither glows nor breathes.
  const dot = page.locator('.status-pill[data-tone="running"] .status-pill-dot').first();
  await expect(dot).toHaveCSS("animation-name", "none");
  await expect(dot).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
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

test("Canopy still opens, and says why, when a proxy answers for a hub that is off", async ({
  page,
  garden,
}) => {
  await garden.use("normal");
  await page.goto("/workspaces");
  await settled(page);
  // The shell is kept by the service worker, once it has this page.
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
  await garden.change({ hub: "bad-gateway" });
  await page.reload();
  await expect(page.getByRole("alert")).toContainText("Couldn’t reach your garden");
  await shot(page, "hub-off--entry");
  await garden.change({ hub: "ok" });
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("heading", { name: "Workspaces" })).toBeVisible();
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
  await page.goto("/machines");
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
  await page.goto("/machines");
  await settled(page);
  const card = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Pumpkin" }) });
  await expect(card).toContainText(/No readings for 1 hour/);
  await expect(card).not.toContainText("CPU: ");
});

test("health that has not loaded is not reported as healthy", async ({ page, garden }) => {
  await garden.use("normal");
  await garden.change({ hub: "hang", only: "/metrics" });
  await page.goto(`/machines#machine-${HUB}`);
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
  await page.goto("/machines");
  await settled(page);
  const card = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Pumpkin" }) });
  await expect(card).toContainText("No room for workspaces on this machine");
  await expect(card).toContainText("CPU: 9%");
  await expect(card).not.toContainText("Disk");
});

test("one machine that stops answering is not the hub going down", async ({ page, garden }) => {
  await garden.use("normal");
  await page.clock.install();
  await page.goto("/workspaces");
  await settled(page);
  // Any appearance counts: a banner that flashes between two polls is still a false alarm.
  await page.evaluate(() => {
    new MutationObserver(() => {
      if (document.querySelector('[data-testid="hub-link"]')) document.body.dataset.alarmed = "yes";
    }).observe(document.body, { childList: true, subtree: true });
  });
  // Pumpkin lost power a moment ago. The hub still hands it every question and waits.
  await garden.change({ machine: { [SECOND]: { silent: true } } });
  // A minute and a half, in steps: the page's clock is the test's, but the hub answers in real
  // time, and a jump of ninety seconds would outrun the answer to any question asked meanwhile.
  for (let step = 0; step < 9; step++) {
    await page.clock.runFor("00:10");
    await page.waitForTimeout(150);
  }
  await expect(page.getByText(/Pumpkin stopped answering/)).toBeVisible();
  await expect(page.getByRole("heading", { name: "shop" })).toBeVisible();
  await expect(page.locator("body")).not.toHaveAttribute("data-alarmed", "yes");
  await expect(page.locator("#main-content")).not.toHaveAttribute("data-hub", "stale");
});

test("a machine that has not answered yet is asked again, not blamed", async ({ page, garden }) => {
  await garden.use("normal");
  // Seen by the hub a moment ago, so not offline; it just does not answer (it is restarting).
  await garden.change({ machine: { [SECOND]: { silent: true } } });
  await page.clock.install();
  await page.goto("/workspaces");
  await page.getByRole("heading", { name: "shop" }).waitFor();
  for (let step = 0; step < 4; step++) {
    await page.clock.runFor("00:10");
    await page.waitForTimeout(150);
  }
  await expect(
    page.getByRole("status").filter({ hasText: "Pumpkin is not answering right now." }),
  ).toBeVisible();
  await expect(page.getByRole("alert").filter({ hasText: /Pumpkin|listing/ })).toHaveCount(0);
  await expect(page.getByTestId("hub-link")).toHaveCount(0);
});

test("when no machine can fetch the release list, that is said once", async ({ page, garden }) => {
  await garden.use("no-releases");
  await page.goto("/machines#updates");
  const card = page.locator("#updates");
  await expect(card.getByRole("heading", { name: "Canopy could not check for updates" })).toBeVisible();
  await expect(card).toContainText("could not fetch the list of releases");
  await expect(card).not.toContainText("Nothing to update");
  await expect(card).not.toContainText("The machine said");
});

test("an update the hub lost track of says so once, and nothing is shown as still working", async ({
  page,
  garden,
}) => {
  await garden.use("update-interrupted");
  await page.goto("/machines#updates");
  const card = page.locator("#updates");
  await expect(card.getByRole("heading", { name: "Update interrupted" })).toBeVisible();
  // Said by the heading and its sentence; no second box repeats it as the hub's words.
  await expect(card.locator(".update-sentence")).toContainText("lost track of it");
  await expect(card.locator(".update-notice")).toHaveCount(0);
  await expect(card).not.toContainText("The hub said");
  // The download was under way when the hub lost track. It is not under way now.
  await expect(card.locator('.update-step[data-state="active"]')).toHaveCount(0);
  await expect(card.getByRole("button", { name: "Check again" })).toBeVisible();
});

test("an expired sign-in is called that, and signing in again is one press", async ({ page, garden }) => {
  await garden.use("normal");
  await page.clock.install();
  await page.goto("/workspaces");
  await settled(page);
  await garden.change({ hub: "sign-in-expired" });
  await page.clock.runFor("01:00");
  const link = page.getByTestId("hub-link");
  await expect(link).toContainText("Your sign-in has expired.");
  await expect(link).not.toContainText("Can’t reach your garden");
  await shot(page, "sign-in-expired--workspaces");
  // The real sign-in page takes over a page load; here the session simply works again.
  await garden.change({ hub: "ok" });
  await Promise.all([page.waitForEvent("load"), link.getByRole("button", { name: "Sign in again" }).click()]);
  await expect(page.getByRole("heading", { name: "shop" })).toBeVisible();
  await expect(link).toHaveCount(0);
});

test("the update check waits its turn behind what the owner is looking at", async ({ page, garden }) => {
  // A machine other than the hub answers one question per visit, in the order they were asked.
  // The update badge asks every machine; asked first, it delays every list on the screen by a visit.
  await garden.use("normal");
  await garden.change({ relayMs: 600 });
  const answered: string[] = [];
  page.on("response", (response) => {
    const path = new URL(response.url()).pathname;
    if (path === "/owner/updates") answered.push("update check");
    if (path === `/owner/nodes/${SECOND}/start-work`) answered.push("workspaces");
  });
  await page.goto("/workspaces");
  await expect(page.getByRole("link", { name: /field-notes/ }).first()).toBeVisible();
  expect(answered[0], "the first thing a machine answered").toBe("workspaces");
});

test("a machine that is still asking to join is not yet one of the garden's machines", async ({
  page,
  garden,
}) => {
  // The hub lists every machine it knows, the ones waiting for approval too. They belong on the
  // "Add a machine" card and nowhere else: there is nothing to open, start or update on them.
  await garden.use("joining-several");
  await page.goto("/machines");
  await settled(page);
  await expect(page.locator(".machine-card")).toHaveCount(3);
  await expect(page.getByText("Unnamed machine")).toHaveCount(0);
  await expect(page.locator("#updates")).not.toContainText(/hasn't joined|Pending|Unnamed/);
  await page.goto("/workspaces");
  await settled(page);
  await expect(page.getByRole("button", { name: /^New workspace on/ })).toHaveCount(3);
  expect((await garden.inspect()).unhandled, "requests the fixture could not answer").toEqual([]);
});
