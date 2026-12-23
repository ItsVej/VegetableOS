// What the stylesheet has to deliver, measured where it is delivered: in a browser.
import { HUB } from "./garden.ts";
import { expect, settled, test } from "./support.ts";

test("the phone's bottom bar keeps each of its four labels on one line", async ({ page, garden }, info) => {
  test.skip(info.project.name !== "phone", "the bottom bar is the phone's navigation");
  await garden.use("attention");
  await page.goto("/workspaces");
  await settled(page);
  const links = page.getByRole("navigation", { name: "Mobile navigation" }).getByRole("link");
  await expect(links).toHaveCount(4);
  const measured = await links.evaluateAll((all) =>
    all.map((link) => {
      const box = link.getBoundingClientRect();
      const range = document.createRange();
      const text = [...link.querySelectorAll("*"), link]
        .flatMap((node) => [...node.childNodes])
        .find(
          (node) =>
            node.nodeType === Node.TEXT_NODE &&
            node.textContent?.trim() &&
            (node.parentElement?.offsetWidth ?? 0) > 0,
        );
      if (text) range.selectNodeContents(text);
      return {
        lines: text ? new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size : 0,
        clipped: link.scrollWidth > link.clientWidth + 1,
        top: Math.round(box.top),
        width: box.width,
      };
    }),
  );
  for (const link of measured) {
    expect(link.lines).toBe(1);
    expect(link.clipped).toBe(false);
  }
  // Four equal columns on one row.
  expect(new Set(measured.map((m) => m.top)).size).toBe(1);
  expect(Math.max(...measured.map((m) => m.width)) - Math.min(...measured.map((m) => m.width))).toBeLessThan(
    2,
  );
});

test("creating a workspace fits one phone screen, from its name to its button", async ({
  page,
  garden,
}, info) => {
  test.skip(info.project.name !== "phone", "a desk has room to spare");
  await garden.use("empty");
  await page.goto("/workspaces");
  await settled(page);
  await page
    .getByRole("button", { name: /^New workspace on/ })
    .first()
    .click();
  await expect(page.getByLabel("Workspace name")).toBeFocused();
  const edge = async (locator: ReturnType<typeof page.locator>) =>
    (await locator.boundingBox()) ?? { y: Number.NaN, height: Number.NaN };
  const top = await edge(page.locator(".topbar"));
  const bottom = await edge(page.getByRole("navigation", { name: "Mobile navigation" }));
  const heading = await edge(page.getByRole("heading", { name: /^New workspace on/ }));
  const create = await edge(page.getByRole("button", { name: "Create workspace" }));
  // Nothing the owner needs is under either bar, and nothing asks for a scroll.
  expect(heading.y).toBeGreaterThanOrEqual(top.y + top.height);
  expect(create.y + create.height).toBeLessThanOrEqual(bottom.y);
});

test("a workspace's header keeps its state, its action and its menu apart on a phone", async ({
  page,
  garden,
}, info) => {
  test.skip(info.project.name !== "phone", "a desk has room to spare");
  await garden.use("normal");
  await page.goto(`/workspaces/${HUB}/atlas-api/setup`);
  await settled(page);
  const header = page.locator(".workspace-header");
  const boxes = await Promise.all(
    [
      header.locator(".status-pill"),
      header.getByRole("button", { name: "Start workspace atlas-api" }),
      header.getByRole("button", { name: "More actions" }),
    ].map((part) => part.boundingBox()),
  );
  type Box = (typeof boxes)[number] | undefined;
  const apart = (a: Box, b: Box) =>
    !a ||
    !b ||
    a.x + a.width <= b.x ||
    b.x + b.width <= a.x ||
    a.y + a.height <= b.y ||
    b.y + b.height <= a.y;
  expect(boxes.every(Boolean), "state, action and menu are all shown").toBe(true);
  expect(apart(boxes[0], boxes[1]), "the state is not under the Start button").toBe(true);
  expect(apart(boxes[1], boxes[2]), "the Start button is not under the menu").toBe(true);
});

test("the tab a workspace opens on is in view on a phone", async ({ page, garden }, info) => {
  test.skip(info.project.name !== "phone", "a desk shows every tab");
  await garden.use("normal");
  await page.goto(`/workspaces/${HUB}/shop/settings`);
  await settled(page);
  const current = page
    .getByRole("navigation", { name: "Workspace sections" })
    .locator('[aria-current="page"]');
  await expect(current).toHaveText("Settings");
  await expect(current).toBeInViewport({ ratio: 1 });
});

test("a hub named after its host keeps its name and its button on one row of a phone", async ({
  page,
  garden,
}, info) => {
  test.skip(info.project.name !== "phone", "the narrow row is the phone's");
  await garden.use("normal");
  // A hub nobody named carries its host name, and those are long.
  await garden.change({ machine: { [HUB]: { name: "burdock-bench-hub-01" } } });
  await page.goto("/workspaces");
  await settled(page);
  const heading = page.getByRole("heading", { name: "burdock-bench-hub-01" });
  const button = page.getByRole("button", { name: "New workspace on burdock-bench-hub-01" });
  const [name, action] = await Promise.all([heading.boundingBox(), button.boundingBox()]);
  if (!name || !action) throw new Error("the hub's row is not on the page");
  // One row: the button starts above the bottom of the name, not below it.
  expect(action.y).toBeLessThan(name.y + name.height);
  expect(action.x + action.width).toBeLessThanOrEqual(390);
  await page.goto("/machines");
  await settled(page);
  const card = page.locator(".machine-card").first();
  await expect(card.getByRole("heading")).toHaveText("burdock-bench-hub-01");
  // The whole name is readable: wrapped if it must, never cut.
  expect(await card.getByRole("heading").evaluate((h) => h.scrollWidth <= h.clientWidth + 1)).toBe(true);
});

test("a name of one word is never split to make room for its button", async ({ page, garden }, info) => {
  test.skip(info.project.name !== "phone", "the narrow row is the phone's");
  await garden.use("normal");
  // The hub's row is the fullest: its name, "Hub", and "Frosted" after a frost.
  await garden.change({ machine: { [HUB]: { name: "Cauliflower", frozen: true } } });
  await page.goto("/workspaces");
  await settled(page);
  const heading = page.getByRole("heading", { name: "Cauliflower" });
  const lines = await heading.evaluate((h) => {
    const range = document.createRange();
    range.selectNodeContents(h);
    return new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size;
  });
  expect(lines).toBe(1);
  const button = page.getByRole("button", { name: "New workspace on Cauliflower" });
  const box = await button.boundingBox();
  if (!box) throw new Error("the hub's button is not on the page");
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(390);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
