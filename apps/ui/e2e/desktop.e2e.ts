// The workspace's own screen, from what the browser paints to what the guest is told.
import { HUB } from "./garden.ts";
import { expect, settled, test } from "./support.ts";

test("the desktop takes the owner's mouse, keys and clipboard", async ({
  page,
  garden,
  context,
  baseURL,
}) => {
  await garden.use("normal");
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: baseURL as string });
  await page.goto(`/workspaces/${HUB}/shop/desktop`);
  await settled(page);
  await page.getByRole("button", { name: "Connect desktop" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Connected" })).toBeVisible();

  const screen = page.locator(".workspace-display canvas");
  expect(await screen.evaluate((c: HTMLCanvasElement) => [c.width, c.height])).toEqual([1280, 720]);
  const pixel = () =>
    screen.evaluate((c: HTMLCanvasElement) => [...(c.getContext("2d")?.getImageData(5, 5, 1, 1).data ?? [])]);
  expect(await pixel()).not.toEqual([0, 0, 0, 0]);
  const events = async () => (await garden.inspect()).desktops[0] ?? [];
  expect(await events()).toContainEqual({ t: "ack", frame: 1 });

  // A phone's keyboard names no key, and the first letter must not delete anything.
  const typed = async () =>
    (await events()).filter((event) => (event as { t: string }).t === "key") as { code: number }[];
  await page.keyboard.insertText("a");
  await expect.poll(async () => (await typed()).map(({ code }) => code)).toEqual([0x1e, 0x1e]);

  const box = await screen.boundingBox();
  if (!box) throw new Error("no screen");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect.poll(events).toContainEqual({ t: "point", x: 640, y: 360, buttons: 1 });
  await expect.poll(events).toContainEqual({ t: "point", x: 640, y: 360, buttons: 0 });

  await page.keyboard.press("Enter");
  await expect.poll(events).toContainEqual({ t: "key", code: 0x1c, down: false });

  await page.evaluate(() => navigator.clipboard.writeText("from my computer\nç"));
  await page.keyboard.press("Control+KeyV");
  await expect.poll(events).toContainEqual({ t: "clip", text: "from my computer\nç" });
  await expect.poll(events).toContainEqual({ t: "key", code: 0x2f, down: true });

  await page.keyboard.press("Control+KeyC");
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("copied in the guest");
  // What the guest copied is newer than anything here, so a paste must not replace it.
  const before = (await events()).length;
  await page.keyboard.press("Control+KeyV");
  await expect
    .poll(async () => (await events()).slice(before))
    .toContainEqual({ t: "key", code: 0x2f, down: true });
  expect((await events()).slice(before).some((event) => (event as { t: string }).t === "clip")).toBe(false);
});
