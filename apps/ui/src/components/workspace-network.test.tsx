import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { request } from "@/lib/api";
import { WorkspaceNetwork } from "./workspace-network";
vi.mock("@/lib/api", () => ({ request: vi.fn() }));
test("loads defaults and saves through the owner session without approval", async () => {
  vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
  vi.mocked(request).mockImplementation(async (method) =>
    method === "GET"
      ? { policy: { other_workspaces: false, local_network: false, internet: false } }
      : { restart_required: true },
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <WorkspaceNetwork node="node" workspace="demo" />
    </QueryClientProvider>,
  );
  const box = screen.getByLabelText("Allow internet");
  await waitFor(() => expect(box).not.toBeDisabled());
  expect(box).not.toBeChecked();
  fireEvent.click(box);
  expect(request).not.toHaveBeenCalledWith("POST", expect.anything(), expect.anything());
  fireEvent.click(box);
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith("POST", "/owner/nodes/node/workspaces/demo/network", {
      other_workspaces: false,
      local_network: false,
      internet: true,
    }),
  );
  expect(await screen.findByText(/Start the workspace again/)).toBeInTheDocument();
});
