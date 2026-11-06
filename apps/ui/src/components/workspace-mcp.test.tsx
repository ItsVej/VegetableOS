import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { WorkspaceMcp, customEntry } from "./workspace-mcp";
const request = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", () => ({ request: (...args: unknown[]) => request(...args) }));
beforeEach(() => {
  request.mockReset();
  request.mockResolvedValue({
    agents: "fleet",
    skills: [],
    revision: "r1",
    machines: {},
    workspace_mcp: { "other/demo": { clock: { type: "catalog", package: "clock" } } },
    mcp_catalog: [{ name: "clock", version: "1.0.0" }],
  });
});
test("catalog save preserves other workspaces and builtin cannot be removed", async () => {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <WorkspaceMcp workspace="node/demo" />
    </QueryClientProvider>,
  );
  await screen.findByLabelText("Server name");
  expect(screen.queryByRole("button", { name: "Remove veg-mcp" })).toBeNull();
  expect(screen.getByText(/enable “Allow internet”/)).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Server name"), { target: { value: "clock" } });
  fireEvent.click(screen.getByText("Add from catalog"));
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith(
      "POST",
      "/owner/instructions",
      expect.objectContaining({
        revision: "r1",
        workspace_mcp: {
          "node/demo": { clock: { type: "catalog", package: "clock" } },
          "other/demo": { clock: { type: "catalog", package: "clock" } },
        },
      }),
    ),
  );
  expect(screen.getByText(/Enter secret values only/)).toBeTruthy();
});

test("literal env, headers and URL tokens never enter the owner transport", () => {
  for (const entry of [
    { type: "remote", url: "https://example.com/mcp", headers: { Authorization: "Bearer secret" } },
    { type: "remote", url: "https://example.com/mcp?token=secret" },
    { type: "stdio", command: "/bin/python", env: { TOKEN: "secret" } },
    { type: "stdio", command: "/bin/python", args: ["--token", "secret"] },
    { type: "remote", url: "https://example.com/mcp/sk-ak-0123456789abcdef0123456789abcdef/sse" },
    { type: "remote", url: "https://example.com/mcp/abcd1234abcd1234abcd1234" },
    {
      type: "stdio",
      command: "/bin/python",
      args: ["Authorization: Bearer ghp_0123456789abcdefghijklmnopqrstuvwxyzAB"],
    },
    { type: "stdio", command: "/bin/python", args: ["--api-key", "value"] },
    { type: "stdio", command: "/bin/python", args: ["-k", "value"] },
    { type: "stdio", command: "/bin/python", args: ["x\tghp_0123456789abcdefghijklmnopqrstuvwxyzAB"] },
    { type: "remote", url: "http://example.com/mcp", env_names: ["API_KEY"] },
  ])
    expect(() => customEntry(JSON.stringify(entry))).toThrow(/credential-free/);
});

test("malformed JSON diagnostics do not echo the pasted input", () => {
  try {
    customEntry('{"secret":"pasted-value"');
    throw new Error("accepted");
  } catch (error) {
    expect(String(error)).not.toContain("pasted-value");
  }
});
