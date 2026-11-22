import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { Instructions } from "./instructions";
import { targetSkill, WorkspaceSkills } from "./workspace-skills";

const skill = {
  name: "review",
  repo: "https://github.com/a/b",
  subpath: "",
  commit: "a".repeat(40),
  enabled: true,
};
it("changes only this workspace, preserves fleet targets, and keeps the draft revision", async () => {
  const initial = {
    agents: "fleet",
    skills: [skill, { ...skill, name: "elsewhere", workspaces: ["other/demo"] }],
    machines: {},
    revision: "original",
  };
  const client = new QueryClient();
  const fetch = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => initial,
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={client}>
      <WorkspaceSkills workspace="node/demo" />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByLabelText("review"));
  expect(screen.queryByLabelText("elsewhere")).not.toBeInTheDocument();
  client.setQueryData(["instructions"], { ...initial, agents: "newer fleet", revision: "newer" });
  fireEvent.click(screen.getByRole("button", { name: "Save workspace skills" }));
  await waitFor(() => expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(true));
  const body = JSON.parse(String(fetch.mock.calls.find(([, o]) => o?.method === "POST")?.[1]?.body));
  expect(body.revision).toBe("original");
  expect(body.agents).toBe("fleet");
  expect(body.skills[0].excluded_workspaces).toEqual(["node/demo"]);
  expect(body.skills[1].workspaces).toEqual(["other/demo"]);
  expect(
    targetSkill({ ...skill, workspaces: ["node/demo", "other/demo"] }, "node/demo", false).workspaces,
  ).toEqual(["other/demo"]);
});
it("adds a new skill only here", async () => {
  const fetch = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => ({ agents: "fleet", skills: [], machines: {}, revision: "r" }),
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceSkills workspace="node/demo" />
    </QueryClientProvider>,
  );
  await screen.findByLabelText("Folder name");
  for (const [label, value] of [
    ["Folder name", "review"],
    ["Repository URL", skill.repo],
    ["Commit SHA (optional; empty means latest)", skill.commit],
  ] as const)
    fireEvent.change(screen.getByLabelText(label), { target: { value } });
  fireEvent.click(screen.getByRole("button", { name: "Add skill here" }));
  fireEvent.click(screen.getByRole("button", { name: "Save workspace skills" }));
  await waitFor(() => expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(true));
  expect(
    JSON.parse(String(fetch.mock.calls.find(([, o]) => o?.method === "POST")?.[1]?.body)).skills[0]
      .workspaces,
  ).toEqual(["node/demo"]);
});
it("fleet drafts retain their original revision across cache refreshes", async () => {
  const initial = { agents: "fleet", skills: [], machines: {}, revision: "original" };
  const client = new QueryClient();
  const fetch = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => initial,
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={client}>
      <Instructions />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByLabelText("Global instructions", { selector: "textarea" }), {
    target: { value: "draft" },
  });
  client.setQueryData(["instructions"], { ...initial, revision: "newer" });
  fireEvent.click(screen.getByRole("button", { name: "Save global instructions" }));
  await waitFor(() => expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(true));
  expect(JSON.parse(String(fetch.mock.calls.find(([, o]) => o?.method === "POST")?.[1]?.body)).revision).toBe(
    "original",
  );
});
it("shows skills installed directly in the workspace alongside managed skills", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url.endsWith("/skills")
          ? {
              state: "running",
              skills: [
                {
                  name: "hello-world",
                  description: "Confirm the example skill is installed.",
                  location: "~/.agents/skills/hello-world",
                },
              ],
            }
          : { agents: "", skills: [], machines: {}, revision: "r" },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceSkills workspace="node/demo" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("hello-world")).toBeInTheDocument();
  expect(screen.getByText("Confirm the example skill is installed.")).toBeInTheDocument();
  expect(screen.getByText("~/.agents/skills/hello-world")).toBeInTheDocument();
});
