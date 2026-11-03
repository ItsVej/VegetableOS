import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { vi, expect, test } from "vitest";
import { RepositoryBinding } from "./repository-binding";
import { request } from "@/lib/api";
vi.mock("@/lib/api", () => ({ request: vi.fn() }));
test("fresh discovery prepares an owner operation and unbind preserves the approval step", async () => {
  vi.mocked(request).mockResolvedValue({ installations: [{ repositories: [{ name: "owner/repo" }] }] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RepositoryBinding node="hub" workspace="demo" status={{ state: "ready", repository: "owner/repo" }} />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByText("Connect repository"));
  await screen.findByLabelText("Repository for demo");
  fireEvent.click(screen.getByText("Prepare repository approval"));
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith("POST", "/owner/nodes/hub/github-connect", {
      action: "bind",
      workspace: "demo",
      repository: "owner/repo",
    }),
  );
  await screen.findByText(/Review the repository operation/);
  fireEvent.click(screen.getByText("Unbind repository"));
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith("POST", "/owner/nodes/hub/github-connect", {
      action: "unbind",
      workspace: "demo",
      repository: "owner/repo",
    }),
  );
});
test("missing workspace binding exposes narrowing unbind and a closed recovery reason", async () => {
  vi.mocked(request).mockClear();
  vi.mocked(request).mockResolvedValue({});
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RepositoryBinding
        node="hub"
        workspace="gone"
        status={{ state: "needs recovery", repository: "owner/retained", reason: "workspace_missing" }}
      />
    </QueryClientProvider>,
  );
  expect(screen.getByText("The workspace is missing. Unbind this repository first.")).toBeTruthy();
  expect(screen.getByText("Connect repository").hasAttribute("disabled")).toBe(true);
  fireEvent.click(screen.getByText("Unbind repository"));
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith("POST", "/owner/nodes/hub/github-connect", {
      action: "unbind",
      workspace: "gone",
      repository: "owner/retained",
    }),
  );
});
