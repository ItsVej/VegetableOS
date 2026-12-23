import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { ApprovalScreen } from "./approval";
import { MachineRemove } from "./machine-remove";
import type { Machine } from "./vegetables";

const garlic: Machine = { node: "node-1", name: "garlic", role: "node", state: "Offline", member: true };
const show = (machine: Machine) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MachineRemove machine={machine} />
    </QueryClientProvider>,
  );
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("prepares the removal of a machine that is switched off, for Approvals", async () => {
  const fetcher = vi.fn().mockResolvedValue({ ok: true, json: async () => ({}) });
  vi.stubGlobal("fetch", fetcher);
  show(garlic);
  fireEvent.click(screen.getByRole("button", { name: "Remove garlic from the fleet" }));
  await screen.findByRole("link", { name: "Review in Approvals" });
  expect(fetcher.mock.calls.map(([path]) => path)).toEqual(["/owner/nodes/node-1/remove"]);
});

it("can remove a member whatever its state says", () => {
  show({ ...garlic, state: "Wants to come back" });
  expect(screen.getByRole("button", { name: "Remove garlic from the fleet" })).toBeEnabled();
});

it.each([
  { ...garlic, role: "hub" },
  { ...garlic, state: "Awaiting approval", member: false },
])("offers nothing for the hub or a machine that has not joined", (machine) => {
  show(machine);
  expect(screen.queryByRole("button")).toBeNull();
});

it("says what happens to the workspaces before the owner approves", () => {
  const operation = {
    kind: "remove-machine",
    node: "node-1",
    target: "fleet",
    parameters: {},
    id: Array(32).fill(7),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  render(
    <ApprovalScreen
      pending={{ operation, digest: "" }}
      credentialId=""
      submit={vi.fn()}
      machineDisplayName="garlic"
    />,
  );
  expect(screen.getByRole("heading", { name: "Remove garlic from the fleet" })).toBeInTheDocument();
  expect(screen.getByText(/workspaces stay on its disk/)).toBeInTheDocument();
  expect(screen.getByText(/cannot come back without your passkey/)).toBeInTheDocument();
});
