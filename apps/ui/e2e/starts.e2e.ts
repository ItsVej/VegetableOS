// A workspace start can take minutes. Canopy follows it from what the hub reports, so leaving,
// reloading, or a proxy giving up on the request never loses it.
import { HUB, SECOND, THIRD } from "./garden.ts";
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
  // The machine boots the workspace and then prepares it: for most of a start the hub already
  // lists it as Running. It is still starting, and every part of the page keeps saying so.
  await expect
    .poll(async () => (await garden.inspect()).world.machines[0]?.workspaces[1]?.state)
    .toBe("Running");
  await page.reload();
  await expect(page.locator(".workspace-header")).toContainText("Starting…");
  await expect(page.getByRole("button", { name: "Starting workspace atlas-api" })).toBeDisabled();
  await expect(page.getByText("This workspace is starting.")).toBeVisible();
  await expect(page.getByText(/Get a notification/)).toHaveCount(0);
  await page.getByRole("button", { name: "More actions" }).click();
  await expect(page.getByRole("menuitem", { name: /Delete/ })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: /Stop/ })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.getByRole("link", { name: "Network", exact: true }).click();
  await expect(page.getByRole("link", { name: /Connect T3 Code/ })).toHaveCount(0);
  await page.getByRole("link", { name: "Set up", exact: true }).click();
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
  await garden.change({ startSeconds: 600, proxySeconds: 1, failStarts: true });
  await page.goto(`/workspaces/${HUB}/atlas-api/setup`);
  await settled(page);
  await page.getByRole("button", { name: "Start workspace atlas-api" }).click();
  await page.waitForResponse((response) => response.status() === 524);
  // The machine gave up: the start is no longer listed and the workspace is still stopped. A hub
  // that restarted meanwhile looks the same, so Canopy says what it knows and no more.
  await garden.change({ starting: {} });
  await expect(
    page.getByRole("alert").filter({ hasText: "Canopy could not confirm that atlas-api started." }),
  ).toBeVisible();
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

test("a start followed from the list ends as started, not as a failure", async ({ page, garden }) => {
  await garden.use("normal");
  await garden.change({ startSeconds: 600 });
  await page.goto("/workspaces");
  await settled(page);
  await page.getByRole("button", { name: "Start workspace atlas-api" }).click();
  await expect(page.getByRole("button", { name: "Starting workspace atlas-api" })).toBeDisabled();
  // The owner reloads: from here Canopy only knows what the hub lists.
  await page.reload();
  const card = page.getByRole("listitem").filter({ has: page.getByRole("link", { name: "atlas-api" }) });
  await expect(card).toContainText("Starting…");
  await garden.change({ starting: {} });
  await expect(card.getByRole("status")).toHaveText("Workspace atlas-api started.");
  await expect(card).toContainText("Running");
  await expect(page.getByRole("alert").filter({ hasText: /atlas-api/ })).toHaveCount(0);
});

test("a start on a machine that is not the hub is followed the same way", async ({ page, garden }) => {
  await garden.use("normal");
  // A real machine visits the hub every two seconds: one command taken, one answer brought, per visit.
  await garden.change({ relayMs: 2000, startSeconds: 600 });
  await page.goto(`/workspaces/${SECOND}/field-notes/setup`);
  await page.getByRole("button", { name: "More actions" }).click();
  await page.getByRole("menuitem", { name: "Stop workspace field-notes" }).click();
  await page.getByRole("button", { name: "Start workspace field-notes" }).click();
  await expect(page.getByRole("button", { name: "Starting workspace field-notes" })).toBeDisabled();
  await page.reload();
  await expect(page.getByRole("button", { name: "Starting workspace field-notes" })).toBeDisabled();
  await expect(page.getByText("This workspace is starting.")).toBeVisible();
  // What the machine can read without waiting for the start is still shown.
  await page.getByRole("link", { name: "Network", exact: true }).click();
  await expect(page.getByText("10.44.0.12")).toBeVisible();
  await expect(page.getByTestId("hub-link")).toHaveCount(0);
  await garden.change({ starting: {} });
  await expect(page.locator(".workspace-header")).toContainText("Running");
  await expect(page.getByRole("status").filter({ hasText: "Workspace field-notes started." })).toBeVisible();
});

test("a machine that goes quiet while it starts a workspace is not reported as gone", async ({
  page,
  garden,
}) => {
  await garden.use("normal");
  // A machine on an older release does one thing at a time: until the start ends it answers
  // nothing, not even its list of workspaces, and the hub lists no start for it.
  await garden.change({ oldRelease: true, startSeconds: 600 });
  await page.clock.install();
  await page.goto(`/workspaces/${SECOND}/field-notes/setup`);
  await page.getByRole("button", { name: "More actions" }).click();
  await page.getByRole("menuitem", { name: "Stop workspace field-notes" }).click();
  await page.getByRole("button", { name: "Start workspace field-notes" }).click();
  await expect(page.getByRole("button", { name: "Starting workspace field-notes" })).toBeDisabled();
  // The page that sent the start knows it is starting, whatever the machine can say meanwhile.
  await expect(page.getByText("This workspace is starting.")).toBeVisible();
  await expect(page.getByText("This workspace is stopped.")).toHaveCount(0);
  // A minute, in steps: every read of the list gives up unanswered.
  for (let step = 0; step < 6; step++) {
    await page.clock.runFor("00:10");
    await page.waitForTimeout(150);
  }
  await expect(page.locator(".workspace-header")).toContainText("Starting…");
  await expect(page.getByText(/listing unavailable/)).toHaveCount(0);
  await expect(page.getByText("This workspace is starting.")).toBeVisible();
  await expect(page.getByTestId("hub-link")).toHaveCount(0);
  await shot(page, "starting--quiet-machine");
  // The owner looks at the list meanwhile: the same story there.
  await page.getByRole("link", { name: "Workspaces" }).first().click();
  const card = page.getByRole("listitem").filter({ has: page.getByRole("link", { name: "field-notes" }) });
  await expect(card.locator(".workspace-card-head")).toContainText("Starting…");
  await expect(card).not.toContainText("Stopped");
  await expect(page.getByText("Pumpkin is busy starting field-notes.")).toBeVisible();
  await expect(page.getByText(/listing unavailable|stopped answering/)).toHaveCount(0);

  await garden.change({ starting: {} });
  await page.clock.runFor("00:05");
  await expect(card).toContainText("Running");
  await expect(card).not.toContainText("Starting…");
  // The page that sent the start has gone; the list still says how it ended.
  await expect(card.getByRole("status")).toHaveText("Workspace field-notes started.");
});

test("making a workspace takes minutes, and the form says so", async ({ page, garden }) => {
  await garden.use("empty");
  await garden.change({ createSeconds: 600 });
  await page.goto("/workspaces");
  await settled(page);
  await page
    .getByRole("button", { name: /New workspace/ })
    .first()
    .click();
  await page.getByLabel("Workspace name").fill("seedling");
  await page.getByRole("button", { name: "Create workspace" }).click();
  const making = page.getByRole("status").filter({ hasText: "seedling" });
  await expect(making).toContainText("a few minutes");
  await expect(page.getByRole("button", { name: "Creating…" })).toBeDisabled();
  await shot(page, "creating--workspaces");
  await garden.change({ createSeconds: 0 });
  await expect(page).toHaveURL(/\/seedling\/setup$/);
});

test("a machine that is busy making a workspace is not blamed for its silence", async ({ page, garden }) => {
  await garden.use("normal");
  // On an older release the machine answers nothing else until the workspace exists.
  await garden.change({ oldRelease: true, createSeconds: 600, machine: { [THIRD]: { workspaces: [] } } });
  await page.clock.install();
  await page.goto("/workspaces");
  await page.getByRole("button", { name: "New workspace on Garlic" }).click();
  await page.getByLabel("Workspace name").fill("seedling");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(page.getByRole("button", { name: "Creating…" })).toBeDisabled();
  for (let step = 0; step < 6; step++) {
    await page.clock.runFor("00:10");
    await page.waitForTimeout(150);
  }
  await expect(page.getByText(/^Creating seedling\./)).toContainText("a few minutes");
  await expect(page.getByText(/Could not refresh availability/)).toHaveCount(0);
  await expect(page.getByText(/listing unavailable|stopped answering|not answering/)).toHaveCount(0);
  await garden.change({ createSeconds: 0 });
  await page.clock.runFor("00:05");
  await expect(page).toHaveURL(/\/seedling\/setup$/);
});

test("a create the owner walks away from ends where they are, with what they typed", async ({
  page,
  garden,
}) => {
  await garden.use("normal");
  await garden.change({ createSeconds: 600 });
  await page.goto("/workspaces");
  await settled(page);
  await page.getByRole("button", { name: "New workspace on Carrot" }).click();
  await page.getByLabel("Workspace name").fill("seedling");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(page.getByRole("button", { name: "Creating…" })).toBeDisabled();
  await page.getByRole("button", { name: "Close" }).first().click();
  // With the form closed, the list is what says a workspace is being made.
  await expect(page.getByText(/^Creating seedling\./)).toContainText("a few minutes");
  await shot(page, "creating--form-closed");
  // Another screen, and something half written there.
  await page.getByRole("link", { name: /^Settings/ }).click();
  await page
    .getByRole("navigation", { name: "Settings sections" })
    .getByRole("link", { name: "Instructions" })
    .click();
  const text = page.getByRole("textbox", { name: "Global instructions" });
  await text.fill("Ask before deleting data. Keep changes small.");
  await garden.change({ createSeconds: 0 });
  await expect
    .poll(async () => (await garden.inspect()).world.machines[0]?.workspaces.map((w) => w.name))
    .toContain("seedling");
  // Long enough for the answer to arrive and for anything it would do to have happened.
  await page.waitForTimeout(1500);
  await expect(page).toHaveURL(/\/settings\/agent-defaults$/);
  await expect(text).toHaveValue("Ask before deleting data. Keep changes small.");
  await page.getByRole("link", { name: /^Workspaces/ }).click();
  await expect(page.getByRole("region", { name: "Carrot" })).toContainText("seedling");
  await expect(page.getByText(/^Creating seedling\./)).toHaveCount(0);
});
