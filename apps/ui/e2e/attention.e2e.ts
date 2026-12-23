// Quiet when all is well, clear when something needs the owner: at every width.
import { alertId, HUB, type Machine, SECOND, THIRD } from "./garden.ts";
import { expect, settled, shot, test } from "./support.ts";

test("a frosted or offline machine says so on the workspaces screen", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto("/workspaces");
  await settled(page);
  const frosted = page.getByRole("region", { name: "Pumpkin" });
  // The machine says it, and so does its workspace: nothing is shown as running on a frosted machine.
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
  await expect(whole).toContainText("field-notes uses the whole machine.");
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

test("a frosted machine says so wherever it is named", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto("/machines");
  await settled(page);
  const card = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Pumpkin" }) });
  await expect(card.getByText("Frosted", { exact: true })).toBeVisible();
  await expect(card.getByText("Online", { exact: true })).toHaveCount(0);
  // Each card's button says whose it is, and the sheet it opens agrees with the card.
  await expect(card.getByRole("button", { name: "View machine" })).toHaveAccessibleDescription("Pumpkin");
  await card.getByRole("button", { name: "View machine" }).click();
  const sheet = page.getByRole("complementary", { name: "Machine details" });
  await expect(sheet.getByText("Frosted", { exact: true }).first()).toBeVisible();
  await expect(sheet.getByText("Online", { exact: true })).toHaveCount(0);
});

test("a notification's link opens the machine it is about, and lets go of it", async ({ page, garden }) => {
  await garden.use("attention");
  const { world } = await garden.inspect();
  const [hub, , third] = world.machines as [Machine, Machine, Machine];
  // The hub's notification for a machine that went offline.
  await page.goto(`/#alert-${alertId(third)}`);
  const sheet = page.getByRole("complementary", { name: "Machine details" });
  await expect(sheet.getByRole("heading", { name: "Garlic" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sheet).toHaveCount(0);
  // And for one that is online and nearly full. Closing it stays closed.
  await page.goto(`/#alert-${alertId(hub)}`);
  await expect(sheet.getByRole("heading", { name: "Carrot" })).toBeVisible();
  await expect(sheet).toContainText("Disk almost full");
  await page.keyboard.press("Escape");
  await expect(sheet).toHaveCount(0);
  await page.waitForTimeout(500);
  await expect(sheet).toHaveCount(0);
  // The same machine is one reload away, without the alert opening anything twice.
  await page.reload();
  await expect(sheet.getByRole("heading", { name: "Carrot" })).toBeVisible();
});

test("an offline machine's sheet names it, and offers what can be done", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto(`/machines#machine-${THIRD}`);
  const sheet = page.getByRole("complementary", { name: "Machine details" });
  await expect(sheet.getByRole("heading", { name: "Garlic" })).toBeVisible();
  await expect(sheet).toContainText("Check that it is switched on and connected.");
  await expect(sheet).not.toContainText(THIRD);
  // Thaw is prepared on the machine itself, so an offline one cannot be thawed.
  await expect(sheet.getByRole("button", { name: /Thaw/ })).toHaveCount(0);
  await expect(sheet.getByText("Needs attention")).toHaveCount(0);
});

test("a hub with no account yet raises no alarm about paused work", async ({ page, garden }) => {
  // No account means no model broker, and the hub's own machine answers that question with an error.
  await garden.use("empty");
  await page.goto(`/machines#machine-${HUB}`);
  const sheet = page.getByRole("complementary", { name: "Machine details" });
  await expect(sheet.getByRole("heading", { name: "Frost and thaw" })).toBeVisible();
  await settled(page);
  await expect(sheet.getByRole("alert")).toHaveCount(0);
  await expect(sheet).not.toContainText("when the machine returns");
});

test("Safety says what to do when the passkey is lost", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto("/settings/safety");
  await expect(page.getByText(/Lost your passkey\?/)).toContainText("veg owner recover");
  await expect(page.getByText(/own screen and keyboard/)).toHaveCount(0);
});

test("Frost everything names the machines that froze and the one it did not reach", async ({
  page,
  garden,
}) => {
  await garden.use("normal");
  await garden.change({ machine: { [THIRD]: { seenAgo: 3 * 86400 } } });
  await page.goto("/workspaces");
  await settled(page);
  await page.getByRole("button", { name: /^Frost everything/ }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Frost everything" }).click();
  const said = page.getByRole("alert").filter({ hasText: "did not confirm" });
  await expect(said).toContainText(
    "Frosted Carrot and Pumpkin. Garlic did not confirm: it is offline. Frost it again when it answers.",
  );
  await expect(page.getByText(/Hub error/)).toHaveCount(0);
  // What froze shows it; the list is not left looking as it did before.
  await expect(
    page.getByRole("region", { name: "Pumpkin" }).getByText("Frosted", { exact: true }).first(),
  ).toBeVisible();
  await shot(page, "frost--one-offline");
  await said.getByRole("button", { name: "Dismiss" }).click();
  await expect(said).toHaveCount(0);
});

test("the update card says a frosted machine is frosted, once, and where to thaw it", async ({
  page,
  garden,
}) => {
  await garden.use("attention");
  await page.goto("/machines#updates");
  await settled(page);
  const updates = page.locator("#updates");
  await expect(updates.getByText("Pumpkin is frosted.")).toHaveCount(1);
  await expect(updates.getByRole("link", { name: "Thaw it" })).toHaveAttribute("href", `#machine-${SECOND}`);
  await expect(updates).not.toContainText(/safety switch|is frozen/);
  await expect(updates).toContainText("Garlic is offline. Turn it on, or update the others without it.");
  // The link opens that machine's sheet, where the thaw is.
  await updates.getByRole("link", { name: "Thaw it" }).click();
  await expect(
    page.getByRole("complementary", { name: "Machine details" }).getByRole("heading", { name: "Pumpkin" }),
  ).toBeVisible();
});

test("a workspace on an offline machine says where it went", async ({ page, garden }) => {
  await garden.use("attention");
  await page.goto(`/workspaces/${THIRD}/sketches/setup`);
  await settled(page);
  await expect(page.getByRole("heading", { name: "sketches" })).toBeVisible();
  await expect(page.getByRole("alert").filter({ hasText: "Garlic is offline" })).toContainText(
    "Its workspaces are on its disk and come back with it.",
  );
  await expect(page.getByText(/not answering right now/)).toHaveCount(0);
  await shot(page, "attention--workspace-offline");
});

test("a signed-out owner who lost the passkey is shown the way back, not first-time setup", async ({
  page,
  garden,
}) => {
  await garden.use("signed-out");
  await page.goto("/");
  await expect(page.getByRole("button", { name: /passkey/i }).first()).toBeVisible();
  await expect(page.getByText(/Set up without a code|no recovery|cannot be recovered/i)).toHaveCount(0);
  await page.getByText("Lost your passkey?").click();
  await expect(page.getByText(/veg owner recover/)).toBeVisible();
  await shot(page, "sign-in--lost-passkey");
});

test("a workspace that did not stay on is named, and can be started again", async ({ page, garden }) => {
  await garden.use("normal");
  await garden.change({ machine: { [HUB]: { off: "atlas-api", alerts: ["workspace_off"] } } });
  await page.goto(`/workspaces/${HUB}/atlas-api/setup`);
  await settled(page);
  await expect(page.getByRole("alert").filter({ hasText: "atlas-api did not stay on" })).toBeVisible();
  await shot(page, "attention--workspace-off");
  await page.goto("/machines");
  await settled(page);
  await expect(page.getByRole("button", { name: "atlas-api did not stay on" })).toBeVisible();
});

test("a workspace that hangs is named, and can be turned off when it does not stop", async ({
  page,
  garden,
}) => {
  await garden.use("normal");
  await garden.change({ machine: { [HUB]: { hung: "shop", alerts: ["stuck_vm"] } } });
  await page.goto("/machines");
  await settled(page);
  await page.getByRole("button", { name: "shop looks stuck" }).click();
  const sheet = page.getByRole("complementary", { name: "Machine details" });
  await expect(sheet).toContainText("shop looks stuck. Open it to stop it or turn it off.");
  await page.goto(`/workspaces/${HUB}/shop/setup`);
  await settled(page);
  const stuck = page.getByRole("alert").filter({ hasText: "shop looks stuck" });
  await expect(stuck).toBeVisible();
  await shot(page, "attention--workspace-stuck");

  const more = page.getByRole("button", { name: "More actions" });
  await more.click();
  await page.getByRole("menuitem", { name: "Stop workspace shop" }).click();
  await expect(page.getByText(/did not shut down in time and is still running/)).toBeVisible();

  // Cutting the power loses work, so it asks first, and "no" changes nothing.
  page.once("dialog", (dialog) => dialog.dismiss());
  await more.click();
  await shot(page, "attention--workspace-turn-off");
  await page.getByRole("menuitem", { name: "Turn off now…" }).click();
  await expect(page.locator(".workspace-header")).toContainText("Running");
  let asked = "";
  page.once("dialog", (dialog) => {
    asked = dialog.message();
    void dialog.accept();
  });
  await more.click();
  await page.getByRole("menuitem", { name: "Turn off now…" }).click();
  await expect(page.getByText("Workspace shop stopped.")).toBeVisible();
  expect(asked).toContain("anything it has not yet saved is lost");
  await expect(page.locator(".workspace-header")).toContainText("Stopped");
  await expect(stuck).toHaveCount(0);
});
