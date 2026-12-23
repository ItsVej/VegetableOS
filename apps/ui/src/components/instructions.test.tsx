import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Instructions } from "./instructions";
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("adds a fleet skill by URL and leaves pin resolution to the host", async () => {
  const fetcher = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => ({ agents: "Rules", skills: [], machines: {}, revision: "r1" }),
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByLabelText("Repository URL"), {
    target: { value: "https://github.com/team/review" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Add skill" }));
  expect(screen.getByText("Added. Save to apply.")).toBeVisible();
  expect(screen.queryByLabelText("Commit SHA")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Save global instructions" }));
  await waitFor(() => expect(fetcher.mock.calls.some((call) => call[1]?.method === "POST")).toBe(true));
  const call = fetcher.mock.calls.find((call) => call[1]?.method === "POST")!;
  expect(JSON.parse(String(call[1]?.body)).skills[0]).toMatchObject({
    repo: "https://github.com/team/review",
    commit: "",
    enabled: true,
    name: "review",
  });
});
it("toggles an existing skill without changing workspace targeting or its pin", async () => {
  const fetcher = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => ({
      agents: "Rules",
      skills: [
        {
          name: "review",
          repo: "https://github.com/a/b",
          subpath: "",
          commit: "a".repeat(40),
          enabled: true,
          workspaces: ["one/demo"],
          excluded_workspaces: ["one/private"],
          files: { "SKILL.md": "data" },
        },
      ],
      machines: {},
      revision: "r1",
    }),
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("checkbox", { name: "review" }));
  expect(screen.queryByText("a".repeat(40))).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Save global instructions" }));
  await waitFor(() => expect(fetcher.mock.calls.some((call) => call[1]?.method === "POST")).toBe(true));
  const call = fetcher.mock.calls.find((call) => call[1]?.method === "POST")!;
  const skill = JSON.parse(String(call[1]?.body)).skills[0];
  expect(skill).toMatchObject({
    enabled: false,
    commit: "a".repeat(40),
    workspaces: ["one/demo"],
    excluded_workspaces: ["one/private"],
  });
  expect(skill.files).toBeUndefined();
});
it("can discard a new skill after a failed save without reloading the page", async () => {
  const fetcher = vi.fn(async (_url: string, options?: RequestInit) =>
    options?.method === "POST"
      ? { ok: false, status: 400, text: async () => "Skill unavailable" }
      : { ok: true, json: async () => ({ agents: "Rules", skills: [], machines: {}, revision: "r1" }) },
  );
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByLabelText("Repository URL"), {
    target: { value: "https://github.com/private/skill" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Add skill" }));
  fireEvent.click(screen.getByRole("button", { name: "Save global instructions" }));
  await screen.findByText(/Skill unavailable/);
  fireEvent.click(screen.getByRole("button", { name: "Discard unsaved changes" }));
  expect(screen.queryByRole("checkbox", { name: "skill" })).toBeNull();
  expect(screen.getByLabelText("Global instructions", { selector: "textarea" })).toHaveValue("Rules");
});

it("reports saved and delivered separately for each machine", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [
              { node: "raw-a", name: "Basil" },
              { node: "raw-b", name: "Carrot" },
              { node: "raw-c", name: "Daikon" },
            ]
          : {
              agents: "Rules",
              skills: [],
              revision: "r1",
              machines: {
                "raw-a": { revision: "old" },
                "raw-b": { revision: "r1", status: "synced; stopped workspaces apply on start" },
                "raw-c": { revision: "r1", error: "demo: guest instructions delivery failed" },
              },
            },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Waiting for this machine/)).toBeVisible();
  expect(screen.getByText(/Delivered to running workspaces/)).toBeVisible();
  expect(screen.getByText(/Not delivered yet: demo: guest instructions delivery failed/)).toBeVisible();
});
it.each([
  ["never saved", {}, false],
  ["emptied after it was saved", { "raw-b": { revision: "r0", status: "synced" } }, true],
])("speaks of delivery only when there is one: %s", async (_, delivered, shown) => {
  const pending = { status: "pending; machine has not acknowledged this revision" };
  const config = { agents: "", skills: [], revision: "r0", machines: { "raw-a": pending, ...delivered } };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => Response.json(url === "/owner/instructions" ? config : [])),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("button", { name: "Save global instructions" })).toBeVisible();
  expect(screen.queryAllByText("Delivery")).toHaveLength(shown ? 1 : 0);
});
it("updates a skill to latest or removes it on save", async () => {
  const fetcher = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => ({
      agents: "Rules",
      skills: [
        { name: "one", repo: "https://github.com/a/one", subpath: "", commit: "a".repeat(40), enabled: true },
        { name: "two", repo: "https://github.com/a/two", subpath: "", commit: "b".repeat(40), enabled: true },
      ],
      machines: {},
      revision: "r1",
    }),
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Update one to latest" }));
  fireEvent.click(screen.getByRole("button", { name: "Remove two" }));
  fireEvent.click(screen.getByRole("button", { name: "Save global instructions" }));
  await waitFor(() => expect(fetcher.mock.calls.some((call) => call[1]?.method === "POST")).toBe(true));
  const body = JSON.parse(String(fetcher.mock.calls.find((call) => call[1]?.method === "POST")![1]?.body));
  expect(body.skills).toHaveLength(1);
  expect(body.skills[0]).toMatchObject({ name: "one", commit: "" });
});
