import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { ApprovalScreen } from "./approval";
import { MachineReturn } from "./machine-return";
import type { Machine } from "./vegetables";

const garlic: Machine = { node: "node-1", name: "garlic", role: "node", state: "Wants to come back" };
const show = (machine: Machine) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MachineReturn machine={machine} />
    </QueryClientProvider>,
  );
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("prepares letting a machine back in, for Approvals", async () => {
  const fetcher = vi.fn().mockResolvedValue({ ok: true, json: async () => ({}) });
  vi.stubGlobal("fetch", fetcher);
  show(garlic);
  fireEvent.click(screen.getByRole("button", { name: "Let garlic back in" }));
  await screen.findByRole("link", { name: "Review in Approvals" });
  expect(fetcher.mock.calls.map(([path]) => path)).toEqual(["/owner/nodes/node-1/return"]);
});

it("shows the hub's own reason when it cannot", async () => {
  const reason = "Another machine is already called garlic. Remove it first.";
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({ ok: false, status: 409, headers: new Headers(), text: async () => reason }),
  );
  show(garlic);
  fireEvent.click(screen.getByRole("button", { name: "Let garlic back in" }));
  expect(await screen.findByText(reason)).toBeInTheDocument();
});

it("offers nothing for a machine that belongs to the fleet", () => {
  show({ ...garlic, state: "Offline" });
  expect(screen.queryByRole("button")).toBeNull();
});

it("tells the owner when not to approve", () => {
  const operation = {
    kind: "return-machine",
    node: "node-1",
    target: "fleet",
    parameters: {
      name: "garlic",
      certificate: "ab".repeat(32),
      model: "ThinkCentre M720q",
      disk_serial: "S3X7",
    },
    id: Array(32).fill(7),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  render(
    <ApprovalScreen
      pending={{ operation, digest: "" }}
      credentialId=""
      submit={vi.fn()}
      machineDisplayName="leek"
    />,
  );
  expect(screen.getByRole("heading", { name: "Let garlic back into the fleet" })).toBeInTheDocument();
  expect(screen.getByText(/workspaces are still on its disk/)).toBeInTheDocument();
  expect(screen.getByText(/removed it or do not recognise it, do not approve/)).toBeInTheDocument();
  expect(screen.getByText(/machine says that it is a ThinkCentre M720q with disk S3X7/)).toBeInTheDocument();
  expect(screen.getByText(/run veg owner recover --finish once it is back/)).toBeInTheDocument();
  expect(document.querySelector(".parameter-summary")?.textContent ?? "").not.toContain("abab");
});
