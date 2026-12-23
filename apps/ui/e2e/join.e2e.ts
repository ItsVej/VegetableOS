// Adding a machine: one question, and one approval. `veg machine add` ends by printing a link
// to this page; the link names the machine by its fingerprint and holds no secret.
import { print } from "./garden.ts";
import { expect, settled, shot, test } from "./support.ts";

const kept = print("3f9c");
const seen = print("c41d");

test("adding a machine starts with one question", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto("/machines");
  await settled(page);
  await page.getByRole("button", { name: "Add a machine" }).click();
  const add = page.locator("#adopt");
  await expect(add.getByText("Which computer do you want to add?")).toBeVisible();
  await add.getByText("A PC you keep using").click();
  await expect(add.getByText("veg machine add <its ssh name>")).toBeVisible();
  await expect(add.getByText("veg iso add")).toBeHidden();
  // The other answer takes its place.
  await add.getByText("A spare PC").click();
  await expect(add.getByText("veg iso add")).toBeVisible();
  await expect(add.getByText("veg machine add <its ssh name>")).toBeHidden();
});

test("the link the command prints opens the one approval, and approves nothing by itself", async ({
  page,
  garden,
}) => {
  await garden.use("kept");
  const asked: string[] = [];
  page.on("request", (request) => {
    if (request.method() === "POST") asked.push(new URL(request.url()).pathname);
  });
  await page.goto(`/machines#join=${kept}`);
  const card = page.locator(".join-card").filter({ hasText: "sorrel-desk (inside Tumbleweed)" });
  await expect(
    card.getByText("This is the machine your command just set up. Its fingerprint matches."),
  ).toBeVisible();
  // The owner came for this, often on a phone: it is on the screen without scrolling.
  await expect(card.getByRole("button", { name: "Approve with passkey" })).toBeInViewport({ ratio: 1 });
  // The hub is Carrot already, and no machine that joined says so: the offered name is a free one.
  await expect(card.locator("select")).toHaveValue("Corn");
  // Nothing to compare by eye and nothing to tick: the button is ready, and waits to be pressed.
  await expect(card.getByRole("checkbox")).toHaveCount(0);
  await expect(card.getByRole("button", { name: "Approve with passkey" })).toBeEnabled();
  await shot(page, "kept--join-link");
  await page.waitForTimeout(4000);
  expect(asked).toEqual([]);
  // The machine that was only seen on the network is not vouched for by any link.
  const other = page.locator(".join-card").filter({ hasText: "Tansy Book 14" });
  await expect(other.getByRole("checkbox")).not.toBeChecked();
});

test("a link to a machine that proved nothing is not taken at its word", async ({ page, garden }) => {
  await garden.use("kept");
  // Only seen on the network: the fingerprint in the link is all there is, and anyone can send a link.
  await page.goto(`/machines#join=${seen}`);
  const card = page.locator(".join-card").filter({ hasText: "Tansy Book 14" });
  await expect(card).toBeVisible();
  await expect(card.getByText(/Its fingerprint matches/)).toHaveCount(0);
  await expect(card.getByRole("checkbox")).not.toBeChecked();
  await expect(page.getByRole("button", { name: /Approve/ }).first()).toBeDisabled();
});

test("a link that arrives before its machine waits for it", async ({ page, garden }) => {
  await garden.use("normal");
  await page.goto(`/machines#join=${kept}`);
  await expect(page.getByText("Waiting for the machine from your link.")).toBeVisible();
  // The machine reaches the hub; the page picks it up without a reload.
  await garden.use("kept");
  await expect(
    page.getByText("This is the machine your command just set up. Its fingerprint matches."),
  ).toBeVisible();
});

test("a link pasted into a Machines tab that is already open is taken up", async ({ page, garden }) => {
  await garden.use("kept");
  await page.goto("/machines");
  await settled(page);
  await expect(page.getByText(/Its fingerprint matches/)).toHaveCount(0);
  await page.evaluate((hash) => {
    location.hash = hash;
  }, `#join=${kept}`);
  await expect(
    page.getByText("This is the machine your command just set up. Its fingerprint matches."),
  ).toBeVisible();
});

test("a machine inside a PC that is asleep says which PC to wake", async ({ page, garden }) => {
  await garden.use("kept");
  await page.goto("/machines");
  const card = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name: "Garlic" }) });
  await expect(card).toContainText("Runs inside garlic-laptop. Wake that PC.");
  await expect(card).toContainText("veg machine status garlic-laptop");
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
