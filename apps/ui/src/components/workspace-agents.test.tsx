import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { WorkspaceAgents } from "./workspace-agents";

it("saves and clears only workspace text with the draft revision and escaped preview", async () => {
  const initial = {
    agents: "fleet text",
    skills: [],
    machines: {},
    revision: "initial",
    workspace_agents: { "other/demo": "keep" },
  };
  const client = new QueryClient();
  const fetch = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => initial,
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={client}>
      <WorkspaceAgents workspace="node/demo" />
    </QueryClientProvider>,
  );
  const textarea = await screen.findByLabelText("Addition for this workspace (optional)", {
    selector: "textarea",
  });
  fireEvent.change(textarea, { target: { value: "<script>text</script>" } });
  expect(screen.getByText(/<script>text<\/script>/, { selector: "pre" })).toHaveTextContent(
    "## Owner fleet instructions fleet text ## Owner workspace instructions <script>text</script>",
  );
  client.setQueryData(["instructions"], { ...initial, revision: "newer" });
  fireEvent.click(screen.getByRole("button", { name: "Save workspace instructions" }));
  await waitFor(() => expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(true));
  const first = JSON.parse(String(fetch.mock.calls.find(([, o]) => o?.method === "POST")?.[1]?.body));
  expect(first).toMatchObject({
    agents: "fleet text",
    revision: "initial",
    workspace_agents: { "node/demo": "<script>text</script>", "other/demo": "keep" },
  });
  await waitFor(() => expect(screen.getByRole("button", { name: "Clear workspace addition" })).toBeEnabled());
  fireEvent.click(screen.getByRole("button", { name: "Clear workspace addition" }));
  await waitFor(() => expect(fetch.mock.calls.filter(([, o]) => o?.method === "POST")).toHaveLength(2));
  const second = JSON.parse(String(fetch.mock.calls.filter(([, o]) => o?.method === "POST")[1]?.[1]?.body));
  expect(second.workspace_agents).toEqual({ "other/demo": "keep" });
});
it("refuses oversized UTF-8 workspace text before saving", async () => {
  const fetch = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => ({ agents: "fleet", skills: [], machines: {}, revision: "r" }),
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceAgents workspace="node/demo" />
    </QueryClientProvider>,
  );
  fireEvent.change(
    await screen.findByLabelText("Addition for this workspace (optional)", { selector: "textarea" }),
    {
      target: { value: "é".repeat(32769) },
    },
  );
  fireEvent.click(screen.getByRole("button", { name: "Save workspace instructions" }));
  expect(screen.getByRole("status")).toHaveTextContent("65536 bytes");
  expect(fetch.mock.calls.every(([, o]) => o?.method !== "POST")).toBe(true);
});
