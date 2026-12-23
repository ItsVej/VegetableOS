// Every main screen, at phone and desktop width, in light and dark: a screenshot and an axe run.
import type { Scenario } from "./garden.ts";
import { HUB } from "./garden.ts";
import { axe, expect, fixture, settled, shot, test, type Violation } from "./support.ts";

// Rules that fail on today's screens. Each entry is deleted by the commit that fixes it; the
// list must only ever shrink.
const known: Record<string, string> = {
  "label-content-name-mismatch": "brand link and frost button name themselves differently from their text",
  region: "the phone top bar sits outside any landmark",
  "link-in-text-block": "inline links are told apart from text by colour alone",
  "heading-order": "machine cards and settings sections skip heading levels",
};
const unexpected = (violations: Violation[]) => violations.filter((v) => !(v.id in known));

const workspace = `/workspaces/${HUB}/shop`;
const screens: [name: string, scenario: Scenario, path: string][] = [
  ["workspaces", "normal", "/workspaces"],
  ["workspaces", "empty", "/workspaces"],
  ["workspaces", "attention", "/workspaces"],
  ["workspaces", "stale", "/workspaces"],
  ["workspaces", "many", "/workspaces"],
  ["workspace-setup", "normal", `${workspace}/setup`],
  ["workspace-network", "normal", `${workspace}/network`],
  ["workspace-settings", "normal", `${workspace}/settings`],
  ["workspace-instructions", "normal", `${workspace}/agent-context`],
  ["models", "normal", "/models"],
  ["models", "empty", "/models"],
  ["approvals", "normal", "/settings/approvals"],
  ["approvals", "attention", "/settings/approvals"],
  ["machines", "normal", "/settings/machines"],
  ["machines", "attention", "/settings/machines"],
  ["machines", "stale", "/settings/machines"],
  ["machines", "many", "/settings/machines"],
  ["machine-detail", "normal", `/settings/machines#machine-${HUB}`],
  ["instructions", "normal", "/settings/agent-defaults"],
  ["safety", "normal", "/settings/safety"],
  ["sign-in", "signed-out", "/"],
  ["first-passkey", "unclaimed", "/"],
];

for (const scheme of ["light", "dark"] as const) {
  test.describe(scheme, () => {
    test.use({ colorScheme: scheme });
    for (const [name, scenario, path] of screens) {
      test(`${scenario} ${name}`, async ({ page, garden }) => {
        await garden.use(scenario);
        await page.goto(path);
        await settled(page);
        await shot(page, `${scenario}--${name}`);
        expect(unexpected(await axe(page, `${scenario}--${name}`)), "axe violations").toEqual([]);
        expect((await garden.inspect()).unhandled, "requests the fixture could not answer").toEqual([]);
      });
    }
  });
}

// Against a real hub there is no scenario to choose: look at whatever it has.
test.describe("real hub", () => {
  test.skip(fixture, "runs only when CANOPY_BASE_URL names a real hub");
  for (const path of [
    "/workspaces",
    "/models",
    "/settings/approvals",
    "/settings/machines",
    "/settings/agent-defaults",
    "/settings/safety",
  ]) {
    test(path, async ({ page }) => {
      await page.goto(path);
      await settled(page);
      await shot(page, `hub--${path.split("/").at(-1)}`);
      expect(unexpected(await axe(page, `hub--${path.split("/").at(-1)}`)), "axe violations").toEqual([]);
    });
  }
});
