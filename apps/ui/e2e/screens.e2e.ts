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

// Against a real hub there is no scenario to choose and nothing may be changed. The walk finds
// what the hub has by reading, opens only what can be closed again, and refuses to send anything
// but a read: a request that would change the hub is stopped before it leaves and fails the test.
test.describe("real hub", () => {
  test.skip(fixture, "runs only when CANOPY_BASE_URL names a real hub");
  test("every screen the hub can show, without changing it", async ({ page }) => {
    test.setTimeout(10 * 60_000);
    const stopped: string[] = [];
    await page.route(
      (url) => /^\/(owner|auth)\//.test(url.pathname),
      async (route) => {
        const request = route.request();
        // Two questions Canopy asks with POST change nothing: which passkey replacements exist.
        const asks =
          request.method() === "POST" &&
          new URL(request.url()).pathname === "/owner/passkey" &&
          ["resume", "archives"].includes((request.postDataJSON() as { action?: string })?.action ?? "");
        if (["GET", "HEAD"].includes(request.method()) || asks) return route.continue();
        stopped.push(`${request.method()} ${new URL(request.url()).pathname}`);
        return route.abort();
      },
    );
    // Read through the page, so the browser's own address and certificate settings apply.
    await page.goto("/workspaces");
    const read = (path: string) =>
      page.evaluate(async (path) => {
        const response = await fetch(path);
        return response.ok ? response.json() : undefined;
      }, path);
    const session = (await read("/auth/status")) as { signed_in?: boolean } | undefined;
    expect(session?.signed_in, "no owner session: pass one in CANOPY_STORAGE_STATE").toBe(true);

    // The first machine, and the first workspace anywhere, give the detail screens something real.
    const machines = (await read("/owner/nodes")) as { node: string }[];
    expect(machines, "the hub lists its machines").toBeInstanceOf(Array);
    let workspace: string | undefined;
    for (const machine of machines) {
      const listing = (await read(`/owner/nodes/${encodeURIComponent(machine.node)}/start-work`)) as
        | { workspaces?: { name: string }[] }
        | undefined;
      const name = listing?.workspaces?.[0]?.name;
      if (name) workspace = `/workspaces/${encodeURIComponent(machine.node)}/${encodeURIComponent(name)}`;
      if (workspace) break;
    }
    const walk: [name: string, path: string][] = [
      ["workspaces", "/workspaces"],
      ["machines", "/machines"],
      ["models", "/models"],
      ["approvals", "/settings/approvals"],
      ["instructions", "/settings/agent-defaults"],
      ["safety", "/settings/safety"],
      ["passkey-help", "/help/passkey-replacement"],
      ["not-found", "/nodes"],
    ];
    // A machine's sheet opens from its address and closes again; nothing on it is pressed.
    if (machines[0])
      walk.push(["machine-sheet", `/machines#machine-${encodeURIComponent(machines[0].node)}`]);
    if (workspace)
      for (const [name, tab] of [
        ["setup", "setup"],
        ["terminal", "terminal"],
        ["desktop", "desktop"],
        ["instructions", "agent-context"],
        ["network", "network"],
        ["settings", "settings"],
      ])
        walk.push([`workspace-${name}`, `${workspace}/${tab}`]);

    for (const [name, path] of walk) {
      await test.step(name, async () => {
        await page.goto(path);
        await settled(page);
        await shot(page, `hub--${name}`);
        expect.soft(await axe(page, `hub--${name}`), `axe violations on ${name}`).toEqual([]);
      });
    }
    expect(stopped, "requests that would have changed the hub").toEqual([]);
  });
});
