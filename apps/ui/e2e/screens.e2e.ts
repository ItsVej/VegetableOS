// Every main screen, at phone and desktop width, in light and dark: a screenshot and an axe run.
import { screens } from "./screens.ts";
import { axe, expect, fixture, settled, shot, test } from "./support.ts";

for (const scheme of ["light", "dark"] as const) {
  test.describe(scheme, () => {
    test.use({ colorScheme: scheme });
    for (const [name, scenario, path, then] of screens) {
      test(`${scenario} ${name}`, async ({ page, garden }) => {
        await garden.use(scenario);
        await page.goto(path);
        await settled(page);
        if (then) {
          await then(page);
          await settled(page);
        }
        await shot(page, `${scenario}--${name}`);
        expect(await axe(page, `${scenario}--${name}`), "axe violations").toEqual([]);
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
      expect(await axe(page, `hub--${path.split("/").at(-1)}`), "axe violations").toEqual([]);
    });
  }
});
