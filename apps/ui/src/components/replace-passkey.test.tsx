import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { ReplacePasskey } from "./replace-passkey";
const mocks = vi.hoisted(() => ({ request: vi.fn(), sign: vi.fn(), save: vi.fn(), prove: vi.fn() }));
vi.mock("@/lib/api", () => ({
  request: mocks.request,
  ApiError: class extends Error {
    status = 403;
  },
}));
vi.mock("@/lib/passkey", () => ({
  config: { rpId: "example.com", origin: "https://example.com" },
  createOwnerCredential: vi.fn(async () => ({})),
  credentialJSON: () => ({ id: "new" }),
  storedCredentialId: () => "old",
  saveCredentialId: mocks.save,
  signOperation: mocks.sign,
  proveReplacement: mocks.prove,
}));
const candidate = { rp: "example.com", origin: "https://example.com", credential: { cred_id: "new" } };
const machines = [
  { node: "node-a", name: "Remote", role: "node" },
  { node: "node-b", name: "Hub", role: "hub" },
];
const pending = (nodes: string[]) => ({
  operation: {
    kind: "rotate-owner",
    node: "batch",
    target: "fleet",
    parameters: {
      nodes: JSON.stringify(nodes),
      rp_id: candidate.rp,
      origin: candidate.origin,
      credential: "a".repeat(64),
    },
  },
  digest: "b".repeat(64),
});
beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  mocks.sign.mockResolvedValue({ signature: "old" });
  mocks.prove.mockResolvedValue({ signature: "new" });
});
it("warns before creation and never replaces on an owner session alone", async () => {
  mocks.request.mockImplementation(async (_m, _p, b) =>
    b.action === "inventory"
      ? machines
      : b.action === "start"
        ? { publicKey: {} }
        : b.action === "candidate"
          ? { candidate, candidate_json: JSON.stringify(candidate) }
          : b.action === "status"
            ? { credential: { cred_id: "old" } }
            : pending(["node-a", "node-b"]),
  );
  render(<ReplacePasskey />);
  expect(screen.getByText(/A signed-in browser cannot replace it/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Create replacement passkey" }));
  await screen.findByRole("heading", { name: "Replace the owner passkey" });
  expect(mocks.sign).not.toHaveBeenCalled();
  expect(mocks.request.mock.calls.some((c) => c[2].action === "finish")).toBe(false);
  expect(JSON.parse(localStorage.getItem("veg-passkey-replacement-v1") || "null").candidate).toEqual(
    candidate,
  );
});
it("shows partial failure, confirms actual pins and retries only old-key machines", async () => {
  localStorage.setItem(
    "veg-passkey-replacement-v1",
    JSON.stringify({ candidate, candidate_json: JSON.stringify(candidate), machines, oldId: "old" }),
  );
  const replaced = new Set<string>();
  let remoteOffline = true;
  mocks.request.mockImplementation(async (_m, _p, b) => {
    if (b.action === "inventory") return machines;
    if (b.action === "status") return { credential: { cred_id: replaced.has(b.node) ? "new" : "old" } };
    if (b.action === "prepare") return pending(b.nodes);
    if (b.action === "finish") {
      if (b.node === "node-a" && remoteOffline) throw new Error("offline");
      replaced.add(b.node);
      return {};
    }
    throw new Error("unexpected action");
  });
  render(<ReplacePasskey />);
  fireEvent.click(screen.getByRole("button", { name: "Check status / retry remaining machines" }));
  await screen.findByRole("button", { name: "Approve replacement with current passkey" });
  fireEvent.click(screen.getByRole("button", { name: "Approve replacement with current passkey" }));
  await screen.findByText(/Remote.*Result unconfirmed/);
  expect(screen.getByText(/Hub.*New passkey confirmed/)).toBeInTheDocument();
  expect(mocks.sign.mock.calls[0]?.[1]).toBe("old");
  expect(mocks.save).toHaveBeenCalledWith("new");
  remoteOffline = false;
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Check status / retry remaining machines" })).toBeEnabled(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Check status / retry remaining machines" }));
  await screen.findByRole("button", { name: "Approve replacement with current passkey" });
  expect(mocks.request.mock.calls.filter((c) => c[2].action === "prepare").at(-1)?.[2].nodes).toEqual([
    "node-a",
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Approve replacement with current passkey" }));
  await screen.findByText(/Remote.*New passkey confirmed/);
  expect(mocks.sign.mock.calls[1]?.[1]).toBe("old");
});
it("finishes without a machine that was removed meanwhile", async () => {
  const gone = { node: "node-c", name: "Sold", role: "node" };
  localStorage.setItem(
    "veg-passkey-replacement-v1",
    JSON.stringify({
      candidate,
      candidate_json: JSON.stringify(candidate),
      machines: [...machines, gone],
      oldId: "old",
    }),
  );
  mocks.request.mockImplementation(async (_m, _p, b) => {
    if (b.action === "inventory") return machines;
    if (b.action === "status" && b.node !== gone.node) return { credential: { cred_id: "new" } };
    throw new Error("unexpected action");
  });
  render(<ReplacePasskey />);
  expect(screen.getByText(/Sold/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Check status / retry remaining machines" }));
  expect(await screen.findByRole("button", { name: "Finish replacement" })).toBeInTheDocument();
  expect(screen.queryByText(/Sold/)).toBeNull();
});
it("preserves both pins when signing is cancelled", async () => {
  localStorage.setItem(
    "veg-passkey-replacement-v1",
    JSON.stringify({ candidate, candidate_json: JSON.stringify(candidate), machines, oldId: "old" }),
  );
  mocks.request.mockImplementation(async (_m, _p, b) =>
    b.action === "inventory"
      ? machines
      : b.action === "status"
        ? { credential: { cred_id: "old" } }
        : pending(["node-a", "node-b"]),
  );
  mocks.sign.mockRejectedValue(new Error("cancelled"));
  render(<ReplacePasskey />);
  fireEvent.click(screen.getByRole("button", { name: "Check status / retry remaining machines" }));
  await screen.findByRole("button", { name: "Approve replacement with current passkey" });
  fireEvent.click(screen.getByRole("button", { name: "Approve replacement with current passkey" }));
  await screen.findByText(/cancelled/);
  expect(mocks.request.mock.calls.some((c) => c[2].action === "finish")).toBe(false);
});

it("resumes the root-validated candidate after browser storage is cleared", async () => {
  mocks.request.mockImplementation(async (_m, _p, b) => {
    if (b.action === "resume")
      return {
        candidate,
        candidate_json: JSON.stringify(candidate),
        nodes: ["node-a", "node-b"],
        oldId: "old",
      };
    if (b.action === "inventory") return machines;
    if (b.action === "inventory") return machines;
    if (b.action === "status") return { credential: { cred_id: "old" } };
    if (b.action === "prepare") return pending(b.nodes);
    throw new Error("unexpected action");
  });
  render(<ReplacePasskey />);
  // Offered because the hub says there is one to resume.
  fireEvent.click(await screen.findByRole("button", { name: "Resume saved replacement" }));
  await screen.findByRole("heading", { name: "Replace the owner passkey" });
  expect(JSON.parse(localStorage.getItem("veg-passkey-replacement-v1") || "null").oldId).toBe("old");
  expect(mocks.sign).not.toHaveBeenCalled();
});
it("says so when the replacement it offered was finished on another device", async () => {
  let saved: unknown = { nodes: ["node-a"], oldId: "old" };
  mocks.request.mockImplementation(async (_m, _p, b) => (b.action === "resume" ? saved : []));
  render(<ReplacePasskey />);
  const resume = await screen.findByRole("button", { name: "Resume saved replacement" });
  saved = null;
  fireEvent.click(resume);
  await screen.findByText("That replacement was finished or archived on another device.");
  expect(screen.queryByRole("button", { name: "Resume saved replacement" })).not.toBeInTheDocument();
});
it("refuses a candidate that differs from the browser-created credential", async () => {
  mocks.request.mockImplementation(async (_m, _p, b) =>
    b.action === "inventory"
      ? machines
      : b.action === "start"
        ? { publicKey: {} }
        : b.action === "candidate"
          ? { candidate_json: JSON.stringify({ ...candidate, credential: { cred_id: "attacker" } }) }
          : { credential: { cred_id: "old" } },
  );
  render(<ReplacePasskey />);
  fireEvent.click(screen.getByRole("button", { name: "Create replacement passkey" }));
  await screen.findByText(/Replacement origin mismatch/);
  expect(mocks.request.mock.calls.some((c) => c[2].action === "prepare")).toBe(false);
  expect(mocks.sign).not.toHaveBeenCalled();
});

it("never asks the old key to sign when the new-key proof fails", async () => {
  localStorage.setItem(
    "veg-passkey-replacement-v1",
    JSON.stringify({ candidate, candidate_json: JSON.stringify(candidate), machines, oldId: "old" }),
  );
  mocks.request.mockImplementation(async (_m, _p, b) =>
    b.action === "inventory"
      ? machines
      : b.action === "status"
        ? { credential: { cred_id: "old" } }
        : pending(["node-a", "node-b"]),
  );
  mocks.prove.mockRejectedValue(new Error("candidate key differs"));
  render(<ReplacePasskey />);
  fireEvent.click(screen.getByRole("button", { name: "Check status / retry remaining machines" }));
  await screen.findByRole("button", { name: "Approve replacement with current passkey" });
  fireEvent.click(screen.getByRole("button", { name: "Approve replacement with current passkey" }));
  await screen.findByText(/candidate key differs/);
  expect(mocks.sign).not.toHaveBeenCalled();
  expect(mocks.request.mock.calls.some((c) => c[2].action === "finish")).toBe(false);
});
it("discards stale browser state without changing the root recovery record or any machine", () => {
  localStorage.setItem(
    "veg-passkey-replacement-v1",
    JSON.stringify({ candidate, candidate_json: JSON.stringify(candidate), machines, oldId: "old" }),
  );
  render(<ReplacePasskey />);
  fireEvent.click(screen.getByRole("button", { name: "Discard this browser’s cached view" }));
  expect(screen.getByRole("button", { name: "Resume saved replacement" })).toBeInTheDocument();
  expect(mocks.request).not.toHaveBeenCalled();
  expect(localStorage.getItem("veg-passkey-replacement-v1")).toBeNull();
});

it("archives only after an explicit current-hub-key approval and retains machine keys", async () => {
  localStorage.setItem(
    "veg-passkey-replacement-v1",
    JSON.stringify({ candidate, candidate_json: JSON.stringify(candidate), machines, oldId: "old" }),
  );
  mocks.request.mockImplementation(async (_m, _p, b) =>
    b.action === "cancel-prepare"
      ? { operation: { ...pending([]).operation, kind: "cancel-owner-rotation" }, digest: "b".repeat(64) }
      : b.action === "status"
        ? { credential: { cred_id: "old" } }
        : {},
  );
  render(<ReplacePasskey />);
  fireEvent.click(screen.getByRole("button", { name: "Abandon this replacement" }));
  await screen.findByRole("button", { name: "Confirm archive with current hub passkey" });
  expect(mocks.sign).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Confirm archive with current hub passkey" }));
  await screen.findByText(/Replacement archived/);
  expect(mocks.sign.mock.calls[0]?.[1]).toBe("old");
  expect(mocks.request.mock.calls.some((c) => c[2].action === "cancel")).toBe(true);
  expect(mocks.request.mock.calls.some((c) => c[2].action === "finish")).toBe(false);
  expect(localStorage.getItem("veg-passkey-replacement-v1")).toBeNull();
});

// The hub answers null when nothing is in progress; a hub from before that answer refuses instead.
it.each([
  ["answers that none is in progress", null],
  ["refuses the question", new Error("no replacement")],
])("offers nothing to resume when the hub %s", async (_how, answer) => {
  mocks.request.mockImplementation(async (_m, _p, b) => {
    if (b.action === "archives") return [];
    if (answer instanceof Error) throw answer;
    return answer;
  });
  render(<ReplacePasskey />);
  await waitFor(() => expect(mocks.request.mock.calls.some((c) => c[2].action === "archives")).toBe(true));
  expect(screen.getByRole("button", { name: "Create replacement passkey" })).toBeVisible();
  expect(screen.queryByRole("button", { name: /Resume/ })).toBeNull();
  expect(screen.queryByRole("button", { name: /Archived/ })).toBeNull();
});
it("offers an archived replacement only when the hub lists one", async () => {
  mocks.request.mockImplementation(async (_m, _p, b) => {
    if (b.action === "archives")
      return [
        {
          id: "a1",
          record: { candidate, candidate_json: JSON.stringify(candidate), nodes: ["node-a"], oldId: "old" },
        },
      ];
    throw new Error("no replacement");
  });
  render(<ReplacePasskey />);
  expect(await screen.findByRole("button", { name: "Resume archived passkey new" })).toBeVisible();
});
