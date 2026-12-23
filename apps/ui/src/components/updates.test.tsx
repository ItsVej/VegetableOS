import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import {
  friendlyReason,
  type Rollout,
  restartText,
  rolloutProgress,
  UpdateBadge,
  Updates,
  updateStatus,
} from "./updates";

const passkey = vi.hoisted(() => ({ sign: vi.fn(), save: vi.fn() }));
vi.mock("@/lib/passkey", () => ({
  signOperation: passkey.sign,
  saveCredentialId: passkey.save,
  storedCredentialId: () => "stored",
}));
vi.mock("@/lib/approval", async (original) => ({
  ...(await original<typeof import("@/lib/approval")>()),
  verifiedChallenge: vi.fn(async () => new Uint8Array(32)),
}));

const target = { version: "v2", image_digest: `sha256:${"a".repeat(64)}`, manifest_digest: "b".repeat(64) };
const row = (node: string, name: string, extra: Record<string, unknown> = {}) => ({
  node,
  name,
  result: {
    current_version: "v1",
    available: true,
    checked_at: 1,
    target,
    progress: { state: "available" },
    ...extra,
  },
});
const pendingFor = (nodes: string[], parameters: Record<string, string> = {}) => ({
  digest: "d".repeat(64),
  operation: {
    kind: "os-update",
    node: "batch",
    target: "fleet",
    id: Array(32).fill(7),
    // Fixed, so two calls compare equal across a second boundary; the expiry check is mocked.
    expires: 4102444800,
    parameters: { ...target, nodes: JSON.stringify(nodes), ...parameters },
  },
});
const assertion = { id: "cred", rawId: "cred", type: "public-key", response: {} };
const now = () => Math.floor(Date.now() / 1000);
const machines = [
  { node: "node-a", name: "Carrot", state: "online" },
  { node: "node-h", name: "Garlic", state: "online", role: "hub" },
];
const twoRows = [
  row("node-h", "Garlic", { preflight: { blockers: [], will_stop: [] } }),
  row("node-a", "Carrot", { preflight: { blockers: [], will_stop: ["demo"] } }),
];
type RolloutNode = NonNullable<Rollout["nodes"]>[number];
const node = (id: string, phase: RolloutNode["phase"], since = now() - 30, extra = {}): RolloutNode => ({
  node: id,
  phase,
  since,
  ...extra,
});

type Reply = { status?: number; text?: string; json?: unknown };
function hub(routes: { rows?: unknown; progress?: () => unknown; prepare?: Reply; approve?: Reply }) {
  const fetch = vi.fn(async (url: string, options?: RequestInit) => {
    const post = options?.method === "POST";
    let reply: Reply = { json: [] };
    if (url === "/owner/updates/progress")
      reply = { json: routes.progress?.() ?? { rollout: null, pending: false, now: now() } };
    else if (url === "/owner/updates") reply = post ? (routes.prepare ?? {}) : { json: routes.rows ?? [] };
    else if (url === "/owner/approvals" && post) reply = routes.approve ?? { json: {} };
    else if (url === "/owner/nodes") reply = { json: machines };
    return {
      ok: !reply.status,
      status: reply.status ?? 200,
      json: async () => reply.json ?? {},
      text: async () => reply.text ?? "",
    };
  });
  vi.stubGlobal("fetch", fetch);
  return {
    fetch,
    posts: (path: string) =>
      fetch.mock.calls
        .filter(([url, options]) => url === path && options?.method === "POST")
        .map(([, options]) => JSON.parse(String(options?.body))),
  };
}
const mount = (badge = false) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      {badge && <UpdateBadge />}
      <Updates />
    </QueryClientProvider>,
  );

beforeEach(() => {
  localStorage.clear();
  passkey.sign.mockReset();
  passkey.save.mockReset();
});

it("asks for the passkey right after the click and then follows the rollout", async () => {
  let rollout: unknown = null;
  const server = hub({
    rows: twoRows,
    prepare: { json: pendingFor(["node-a", "node-h"]) },
    progress: () => ({ rollout, pending: false, now: now() }),
  });
  passkey.sign.mockImplementation(async () => {
    expect(await screen.findByText("Waiting for your passkey…")).toBeVisible();
    expect(screen.getByText("VegetableOS v2 on Carrot and Garlic")).toBeVisible();
    rollout = {
      state: "staging",
      target,
      started_at: now() - 40,
      current: "node-a",
      hub: "node-h",
      nodes: [node("node-a", "downloading"), node("node-h", "waiting")],
    };
    return assertion;
  });
  mount();
  expect(await screen.findByText("VegetableOS v2 is ready")).toBeVisible();
  // The consequences are on screen before anything is approved; the hub is listed last.
  expect(
    screen.getByText(/1 running workspace will stop and start again after the restart.*demo/),
  ).toBeVisible();
  expect(screen.getByText(/Canopy goes offline for 1–3 minutes/)).toBeVisible();
  expect(screen.getAllByRole("checkbox").map((box) => box.getAttribute("aria-label"))).toEqual([
    "Carrot",
    "Garlic",
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Update 2 machines" }));
  expect(await screen.findByText("Updating to v2")).toBeVisible();
  expect(server.posts("/owner/updates")).toEqual([{ nodes: ["node-a", "node-h"] }]);
  expect(passkey.sign).toHaveBeenCalledWith(pendingFor(["node-a", "node-h"]), "stored");
  expect(server.posts("/owner/approvals")).toEqual([
    { operation: pendingFor(["node-a", "node-h"]).operation, assertion },
  ]);
  expect(passkey.save).toHaveBeenCalledWith("cred");
  expect(screen.getByText(/^Downloading to Carrot \(1 of 2\) · about \d+ min left$/)).toBeVisible();
  expect(screen.getByText("Goes last")).toBeVisible();
  const bar = screen.getByRole("progressbar");
  expect(Number(bar.getAttribute("aria-valuenow"))).toBeGreaterThan(10);
  expect(Number(bar.getAttribute("aria-valuenow"))).toBeLessThan(35);
  expect(screen.queryByRole("button", { name: /Update/ })).toBeNull();
});

it("updates only the machines left selected", async () => {
  const server = hub({ rows: twoRows, prepare: { json: pendingFor(["node-a"]) } });
  passkey.sign.mockResolvedValue(assertion);
  mount();
  fireEvent.click(await screen.findByLabelText("Garlic"));
  expect(screen.queryByText(/Canopy goes offline/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Update Carrot" }));
  expect(await screen.findByText("Checking your approval")).toBeVisible();
  expect(server.posts("/owner/updates")).toEqual([{ nodes: ["node-a"] }]);
});

it("clears the request when the passkey prompt is closed", async () => {
  const server = hub({ rows: twoRows, prepare: { json: pendingFor(["node-a", "node-h"]) } });
  passkey.sign.mockRejectedValue(new Error("Passkey ceremony cancelled"));
  mount();
  fireEvent.click(await screen.findByRole("button", { name: "Update 2 machines" }));
  expect(await screen.findByText("No changes made")).toBeVisible();
  expect(screen.getByText("The passkey prompt was closed, so nothing was approved.")).toBeVisible();
  await waitFor(() => expect(server.posts("/owner/approvals/dismiss")).toEqual([{ id: "07".repeat(32) }]));
  expect(server.posts("/owner/approvals")).toEqual([]);
  expect(screen.getByRole("button", { name: "Try again" })).toHaveFocus();
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  expect(screen.getByRole("button", { name: "Update 2 machines" })).toBeEnabled();
});

it("offers a fresh click when the browser refuses a prompt without one", async () => {
  const server = hub({ rows: twoRows, prepare: { json: pendingFor(["node-a", "node-h"]) } });
  passkey.sign.mockRejectedValueOnce(Object.assign(new Error("denied"), { name: "NotAllowedError" }));
  passkey.sign.mockResolvedValueOnce(assertion);
  mount();
  fireEvent.click(await screen.findByRole("button", { name: "Update 2 machines" }));
  fireEvent.click(await screen.findByRole("button", { name: "Approve with passkey" }));
  expect(await screen.findByText("Checking your approval")).toBeVisible();
  expect(server.posts("/owner/updates")).toHaveLength(1);
  expect(server.posts("/owner/approvals/dismiss")).toEqual([]);
  expect(server.posts("/owner/approvals")).toHaveLength(1);
});

it.each([
  ["other machines", pendingFor(["node-a"])],
  ["another release", pendingFor(["node-a", "node-h"], { version: "v3" })],
  [
    "another target",
    {
      ...pendingFor(["node-a", "node-h"]),
      operation: { ...pendingFor(["node-a", "node-h"]).operation, node: "node-a" },
    },
  ],
  ["extra parameters", pendingFor(["node-a", "node-h"], { extra: "1" })],
])("refuses to sign an approval for %s", async (_case, pending) => {
  hub({ rows: twoRows, prepare: { json: pending } });
  mount();
  fireEvent.click(await screen.findByRole("button", { name: "Update 2 machines" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "This approval doesn't match what you selected. Nothing was signed.",
  );
  expect(passkey.sign).not.toHaveBeenCalled();
});

it("explains a hub refusal in plain words", async () => {
  hub({ rows: twoRows, prepare: { status: 409, text: "Carrot: node is offline" } });
  mount();
  fireEvent.click(await screen.findByRole("button", { name: "Update 2 machines" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Carrot is offline. Turn it on, or update the others without it.",
  );
  expect(passkey.sign).not.toHaveBeenCalled();
});

it("never resends a signed approval whose result is unknown", async () => {
  const server = hub({
    rows: twoRows,
    prepare: { json: pendingFor(["node-a", "node-h"]) },
    approve: { status: 502 },
  });
  passkey.sign.mockResolvedValue(assertion);
  mount();
  fireEvent.click(await screen.findByRole("button", { name: "Update 2 machines" }));
  expect(await screen.findByText("Result unconfirmed")).toBeVisible();
  expect(screen.getByText(/The hub may have started it/)).toBeVisible();
  expect(server.posts("/owner/approvals")).toHaveLength(1);
  expect(passkey.save).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: /Try again|Update 2/ })).toBeNull();
});

it("shows why a rollout stopped and what happened to each machine", async () => {
  hub({
    rows: twoRows,
    progress: () => ({
      pending: false,
      now: now(),
      rollout: {
        state: "failed",
        target,
        started_at: now() - 600,
        finished_at: now() - 5,
        hub: "node-h",
        nodes: [node("node-a", "healthy"), node("node-h", "rolled_back")],
        failure: { node: "node-h", step: "apply", reason: "workspace demo is frozen; thaw it first" },
      },
    }),
  });
  mount(true);
  expect(await screen.findByText("Update stopped partway")).toBeVisible();
  expect(screen.getByText(/1 of 2 machines is on v2/)).toBeVisible();
  expect(screen.getByRole("alert")).toHaveTextContent("demo on Garlic is frozen. Thaw it before updating.");
  expect(screen.getByText("Healthy on v2")).toBeVisible();
  expect(screen.getByText("Went back to v1. It's safe, and you can approve the update again.")).toBeVisible();
  expect(screen.getByText("Update stopped")).toBeVisible();
  expect(screen.getByRole("progressbar")).toHaveAttribute("data-tone", "stopped");
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  expect(await screen.findByText("VegetableOS v2 is ready")).toBeVisible();
  expect(screen.queryByText("Update stopped")).toBeNull();
});

it("stays calm while the hub restarts", async () => {
  hub({
    rows: twoRows,
    progress: () => ({
      pending: false,
      now: now(),
      rollout: {
        state: "restarting_hub",
        target,
        started_at: now() - 600,
        current: "node-h",
        hub: "node-h",
        nodes: [node("node-a", "healthy"), node("node-h", "restarting", now() - 72)],
      },
    }),
  });
  mount(true);
  expect(
    await screen.findByText("Your hub is restarting. Canopy will be right back.", { selector: "strong" }),
  ).toBeVisible();
  expect(screen.getByText(/Keep this tab open\. Usually 1–3 minutes · 1:1\d/)).toBeVisible();
  expect(screen.getByText("Updating 1/2")).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("status")).toHaveTextContent("Your hub is restarting");
  expect(Number(screen.getByRole("progressbar").getAttribute("aria-valuenow"))).toBeLessThan(100);
});

it("celebrates only once every machine reports healthy", async () => {
  hub({
    rows: [],
    progress: () => ({
      pending: false,
      now: now(),
      rollout: {
        state: "applied",
        target,
        started_at: now() - 1050,
        finished_at: now() - 30,
        hub: "node-h",
        nodes: [node("node-a", "healthy"), node("node-h", "healthy")],
      },
    }),
  });
  mount();
  expect(await screen.findByText("Your garden is up to date")).toBeVisible();
  expect(screen.getByText("2 machines on VegetableOS v2 · took 17 min")).toBeVisible();
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "100");
  expect(screen.getByRole("link", { name: "Open workspaces" })).toHaveAttribute("href", "/workspaces");
  expect(screen.getByText(/start again on their own/)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.queryByRole("progressbar")).toBeNull();
});

it("blocks a machine whose workspaces are not ready and says why", async () => {
  hub({
    rows: [
      row("node-a", "Carrot", {
        preflight: { blockers: [{ code: "workspace_frozen", workspace: "demo" }], will_stop: [] },
      }),
      row("node-h", "Garlic", { preflight: { blockers: [{ code: "frost" }], will_stop: [] } }),
      row("node-c", "Corn", { preflight: { blockers: [{ code: "workspace_busy" }], will_stop: [] } }),
    ],
  });
  mount(true);
  expect(await screen.findByText("demo on Carrot is frozen. Thaw it before updating.")).toBeVisible();
  // Frosted is the word every other screen uses, and the way to thaw is one press away.
  const frosted = screen.getByText(/Garlic is frosted\./);
  expect(frosted).toHaveTextContent("Garlic is frosted. Thaw it before updating.");
  expect(within(frosted).getByRole("link", { name: "Thaw it" })).toHaveAttribute("href", "#machine-node-h");
  expect(
    screen.getByText("Corn has a workspace that is starting or stopping. Try again in a minute."),
  ).toBeVisible();
  expect(screen.getByText("A few things need tending first.")).toBeVisible();
  expect(screen.queryByRole("button", { name: /^Update/ })).toBeNull();
  expect(screen.queryByText("Update available")).toBeNull();
});

it.each(["staged", "undo_failed", "failed"])(
  "updates a machine that already downloaded one (%s)",
  async (state) => {
    const progress = { state, pending_health: true, target: { version: "3.5.1" } };
    hub({ rows: [row("node-a", "Carrot", { progress })] });
    mount(true);
    expect(await screen.findByText("3.5.1 is downloaded and starts at the next restart.")).toBeVisible();
    expect(screen.getByRole("button", { name: "Update Carrot" })).toBeEnabled();
    expect(screen.getByText("Update available")).toBeVisible();
  },
);

it.each([
  // No machine gave a version: Canopy knows nothing, whatever the reasons were.
  [["release download failed", "node is offline"], "Canopy could not check for updates"],
  // One is up to date, and the other answered that it could not look.
  [[undefined, "release download failed"], "Some machines could not be checked"],
  // One is up to date, and the other gave no answer at all.
  [[undefined, "node is offline"], "Every machine that answers is up to date"],
])("titles the card with only what was checked (%j)", async (errors, title) => {
  const current = { available: false, target: undefined, progress: { state: "healthy" } };
  hub({
    rows: errors.map((error, index) =>
      error
        ? { node: `node-${index}`, name: ["Carrot", "Pumpkin"][index], error }
        : row(`node-${index}`, ["Carrot", "Pumpkin"][index]!, current),
    ),
  });
  mount();
  expect(await screen.findByRole("heading", { name: title })).toBeVisible();
  expect(screen.queryByRole("heading", { name: "Nothing to update right now" })).toBeNull();
});

it("does not offer an update to a machine that is still downloading one", async () => {
  const progress = { state: "approved", pending_health: true, target: { version: "3.5.1" } };
  hub({ rows: [row("node-a", "Carrot", { progress })] });
  mount(true);
  expect(await screen.findByText("3.5.1 is still downloading.")).toBeVisible();
  expect(screen.queryByText(/starts at the next restart/)).toBeNull();
  expect(screen.queryByRole("button", { name: /^Update/ })).toBeNull();
});

it("does not offer an update that an older machine would refuse", async () => {
  const progress = { state: "undo_failed", pending_health: true, target: { version: "3.5.1" } };
  hub({ rows: [row("node-a", "Carrot", { resumable: false, progress })] });
  mount(true);
  expect(
    await screen.findByText("Carrot can only be updated again after a restart, which may start 3.5.1."),
  ).toBeVisible();
  expect(screen.queryByRole("button", { name: /^Update/ })).toBeNull();
});

it.each([false, true])("distinguishes current machines from a failed check (%s)", async (failed) => {
  hub({
    rows: [
      {
        node: "one",
        name: "Basil",
        ...(failed
          ? { error: "Machine unreachable" }
          : { result: { current_version: "3.5.0", available: false, progress: { state: "healthy" } } }),
      },
    ],
  });
  mount(true);
  if (failed) {
    expect(
      // There are no others here, and nothing is known about this one.
      await screen.findByText("Basil is offline, so its version is not checked."),
    ).toBeVisible();
    expect(screen.queryByText("Your garden is up to date")).toBeNull();
  } else expect(await screen.findByText("Every machine is on VegetableOS 3.5.0.")).toBeVisible();
  expect(screen.queryByRole("button", { name: /^Update/ })).toBeNull();
  expect(screen.queryByText("Update available")).toBeNull();
});

it("falls back to the embedded rollout of an older hub", async () => {
  // An older hub answers every route with the plan; its rows still carry the rollout.
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      json: async () => [
        row("node-a", "Carrot", {
          progress: { state: "undo_failed", error: "Inspect staged deployment" },
          rollout: { state: "failed", error: "UNDO FAILED on Carrot" },
        }),
      ],
    })),
  );
  mount(true);
  expect(await screen.findByText("Update stopped. Nothing changed")).toBeVisible();
  expect(screen.getByRole("alert")).toHaveTextContent("The hub said: UNDO FAILED on Carrot");
  expect(screen.getByText("The machine said: Inspect staged deployment")).toBeVisible();
  expect(screen.queryByRole("button", { name: /^Update/ })).toBeNull();
});

it("moves the bar only as far as the hub has confirmed", () => {
  const at = 10_000;
  const rollout = {
    state: "staging",
    started_at: at - 5000,
    hub: "h",
    nodes: [node("a", "downloading", at - 100_000), node("h", "waiting", at)],
  };
  // However long a step runs, it stays short of the next boundary (2 + 5 of 20 units).
  const stuck = rolloutProgress(rollout, at);
  expect(stuck.percent).toBeLessThan(35);
  expect(stuck.eta).toBe("Taking longer than usual. Still working.");
  const fresh = rolloutProgress(
    { ...rollout, nodes: [node("a", "downloading", at), node("h", "waiting", at)] },
    at,
  );
  expect(fresh.percent).toBe(10);
  expect(fresh.eta).toBe("about 11 min left");
  // A measured first download replaces the typical estimate for the machines still to come.
  const learned = rolloutProgress(
    {
      ...rollout,
      nodes: [
        node("a", "downloaded", at, { phases: { downloading: { started_at: at - 60, finished_at: at } } }),
        node("h", "downloading", at),
      ],
    },
    at,
  );
  expect(learned.eta).toBe("about 5 min left");
  expect(
    rolloutProgress({ ...rollout, state: "restarting_hub", nodes: [node("h", "restarting", 0)] }, at).percent,
  ).toBeLessThan(100);
  expect(rolloutProgress({ ...rollout, state: "applied", nodes: [node("h", "healthy")] }, at).percent).toBe(
    100,
  );
});

it("words known refusals plainly and passes unknown ones through", () => {
  expect(friendlyReason("an update is already running")).toBe("An update is already under way.");
  expect(friendlyReason("carrot: workspace demo is frozen; thaw it first")).toBe(
    "demo on carrot is frozen. Thaw it before updating.",
  );
  expect(friendlyReason("selected machines do not agree on the signed release")).toBe(
    "Your machines see different releases. Check again in a minute.",
  );
  expect(friendlyReason("carrot: not newer than this machine's image")).toBe(
    "carrot already runs this release or a newer one.",
  );
  expect(friendlyReason("disk is full‮", "Corn", "The machine said")).toBe(
    "The machine said: disk is full\\u{202E}",
  );
});

it("shows release availability and lifecycle outcomes without raw available progress", () => {
  const result = {
    available: true,
    target: { version: "v2" },
    progress: { state: "available" },
  } as Parameters<typeof updateStatus>[0];
  expect(updateStatus(result)).toBe("Update available v2");
  for (const [state, label] of Object.entries({
    staged: "Staged",
    restarting: "Restarting",
    healthy: "Healthy",
    rolled_back: "Rolled back",
    failed: "Failed",
  })) {
    expect(updateStatus({ ...result, progress: { state } })).toBe(label);
  }
  expect(updateStatus({ ...result, available: false })).toBe("Up to date");
  expect(updateStatus({ ...result, available: false, reason: "already installed" })).toBe("Up to date");
  expect(updateStatus({ ...result, available: false, reason: "older than the installed release" })).toBe(
    "older than the installed release",
  );
});

it("lists only the workspaces an update could not start again, with what to do", () => {
  const result = {
    available: false,
    target: { version: "v2" },
    progress: {
      state: "healthy",
      restarted: {
        demo: "ok",
        win: "already_running",
        gone: "not_found",
        old: "upgrade_required",
        held: "task_paused",
        slow: "pending",
        odd: "failed",
      },
    },
  } as unknown as Parameters<typeof restartText>[0];
  const lines = restartText(result);
  expect(lines).toHaveLength(4);
  expect(lines[0]).toMatch(/^old stayed stopped .*sudo veg-node workspace upgrade old/);
  expect(lines[1]).toMatch(/^held stayed stopped .*under Frost and thaw/);
  expect(lines[2]).toBe("slow is starting again after the update.");
  expect(lines[3]).toBe("odd didn't start again after the update. Start it from Workspaces.");
  expect(restartText({ ...result, progress: { state: "healthy" } })).toEqual([]);
});
