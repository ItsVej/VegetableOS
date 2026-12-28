import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test as base, expect, type Page } from "@playwright/test";
import type { Machine, Scenario, World } from "./garden.ts";

const axeSource = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
/** True when the suite drives the invented garden rather than a real hub. */
export const fixture = !process.env.CANOPY_BASE_URL;
const evidence = process.env.CANOPY_EVIDENCE ?? "test-results";
const stage = process.env.CANOPY_STAGE ?? "current";

type Patch = Partial<World> & { machine?: Record<string, Partial<Machine>> };
export type Garden = {
  /** Start this test's own garden in the named scenario. */
  use(scenario: Scenario): Promise<void>;
  /** Change the garden while the page is open: hang the hub, age a machine, slow a start. */
  change(patch: Patch): Promise<void>;
  /** The garden as the server sees it, with any request no handler answered. */
  inspect(): Promise<{ world: World; unhandled: string[]; desktops: unknown[][] }>;
};

export const test = base.extend<{ garden: Garden }>({
  garden: async ({ context, request, baseURL }, use) => {
    let id = "";
    const needFixture = () =>
      base.skip(!fixture, "needs the fixture garden; a real hub chooses its own data");
    await use({
      async use(scenario) {
        needFixture();
        const response = await request.post("/__fixture/sessions", { data: { scenario } });
        id = ((await response.json()) as { id: string }).id;
        await context.addCookies([{ name: "canopy_fixture", value: id, url: baseURL as string }]);
      },
      async change(patch) {
        needFixture();
        expect((await request.post(`/__fixture/sessions/${id}`, { data: patch })).ok()).toBe(true);
      },
      async inspect() {
        needFixture();
        return (await request.get(`/__fixture/sessions/${id}`)).json();
      },
    });
  },
});
export { expect };

/**
 * Wait until the app has stopped loading: no "Checking…" text and a quarter second without a
 * request in flight. Polling screens never go fully idle and a hung hub never answers, so this
 * gives up quietly after a few seconds instead of failing.
 */
export async function settled(page: Page) {
  let pending = 0;
  let quietSince = Date.now();
  const started = () => {
    pending += 1;
  };
  const ended = () => {
    pending = Math.max(0, pending - 1);
    quietSince = Date.now();
  };
  page.on("request", started);
  page.on("requestfinished", ended);
  page.on("requestfailed", ended);
  const deadline = Date.now() + 6000;
  await page.waitForLoadState("domcontentloaded");
  while (Date.now() < deadline) {
    const loading = await page.getByText(/^(Checking|Loading|Opening)\b.*…$/).count();
    if (!loading && pending === 0 && Date.now() - quietSince >= 250) break;
    await page.waitForTimeout(50);
  }
  page.off("request", started);
  page.off("requestfinished", ended);
  page.off("requestfailed", ended);
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
}

/** Screenshots go under <evidence>/<stage>/<viewport>-<scheme>/. */
async function folder(page: Page) {
  const dark = await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches);
  return `${evidence}/${stage}/${base.info().project.name}-${dark ? "dark" : "light"}`;
}
export async function shot(page: Page, name: string) {
  const directory = await folder(page);
  // What the owner sees on arrival, then the whole page. Fixed bars sit mid-page in the long one.
  await page.screenshot({ path: `${directory}/${name}.png`, animations: "disabled" });
  await page.screenshot({ path: `${directory}/${name}.full.png`, fullPage: true, animations: "disabled" });
}

export type Violation = { id: string; impact: string; nodes: { target: string[]; summary: string }[] };
/** axe-core in the real browser, where contrast and layout rules can actually be judged. */
export async function axe(page: Page, name: string): Promise<Violation[]> {
  await page.evaluate(`${axeSource}; undefined`);
  const violations: Violation[] = await page.evaluate(async () => {
    // biome-ignore lint/suspicious/noExplicitAny: axe is injected at run time
    const result = await (window as any).axe.run(document, {
      runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"],
    });
    return result.violations.map(
      (v: { id: string; impact: string; nodes: { target: string[]; failureSummary: string }[] }) => ({
        id: v.id,
        impact: v.impact,
        nodes: v.nodes.map((n) => ({ target: n.target, summary: n.failureSummary })),
      }),
    );
  });
  // Keep the findings beside the screenshot they describe.
  const directory = await folder(page);
  mkdirSync(directory, { recursive: true });
  writeFileSync(`${directory}/${name}.axe.json`, `${JSON.stringify(violations, null, 2)}\n`);
  return violations;
}
