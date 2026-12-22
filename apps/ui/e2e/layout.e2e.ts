// What the stylesheet has to deliver, measured where it is delivered: in a browser.
import { expect, settled, test } from "./support.ts";

test("the phone's bottom bar keeps each of its three labels on one line", async ({ page, garden }, info) => {
  test.skip(info.project.name !== "phone", "the bottom bar is the phone's navigation");
  await garden.use("attention");
  await page.goto("/workspaces");
  await settled(page);
  const links = page.getByRole("navigation", { name: "Mobile navigation" }).getByRole("link");
  await expect(links).toHaveCount(3);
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
  // Three equal columns on one row.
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
