import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { Instructions } from "./instructions";
it("edits and previews instructions and pins skills through the owner session only", async () => {
  const fetch = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => ({ agents: "original", skills: [], machines: {} }),
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByLabelText("Fleet AGENTS.md"), { target: { value: "fleet guidance" } });
  expect(screen.getByText("fleet guidance", { selector: "pre" })).toBeVisible();
  fireEvent.change(screen.getByLabelText("Folder name"), { target: { value: "review" } });
  fireEvent.change(screen.getByLabelText("Repository URL"), { target: { value: "https://github.com/a/b" } });
  fireEvent.change(screen.getByLabelText("Commit SHA"), { target: { value: "a".repeat(40) } });
  fireEvent.click(screen.getByRole("button", { name: "Add skill" }));
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  await waitFor(() => expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(true));
  const [, options] = fetch.mock.calls.find(([, o]) => o?.method === "POST")!;
  expect(JSON.parse(String(options?.body))).toEqual({
    agents: "fleet guidance",
    skills: [
      { name: "review", repo: "https://github.com/a/b", subpath: "", commit: "a".repeat(40), enabled: true },
    ],
  });
  expect(fetch.mock.calls.every(([url]) => url === "/owner/instructions")).toBe(true);
});

it("explicitly updates, disables and removes skills before saving", async () => {
  const fetch = vi.fn(async (_url: string, _options?: RequestInit) => ({
    ok: true,
    json: async () => ({
      agents: "guide",
      revision: "revision",
      skills: [
        {
          name: "review",
          repo: "https://github.com/a/b",
          subpath: "skills/review",
          commit: "a".repeat(40),
          enabled: true,
        },
      ],
      machines: { machine: { revision: "revision", status: "Synced" } },
    }),
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByLabelText("Commit for review"), { target: { value: "b".repeat(40) } });
  fireEvent.click(screen.getByLabelText("Enabled review"));
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  await waitFor(() => expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(true));
  const call = fetch.mock.calls.find(([, o]) => o?.method === "POST");
  expect(JSON.parse(String(call?.[1]?.body)).skills[0]).toMatchObject({
    commit: "b".repeat(40),
    enabled: false,
  });
  await screen.findByText("Saved. Offline machines sync when they reconnect.");
  fireEvent.click(screen.getByRole("button", { name: "Remove review" }));
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  await waitFor(() => expect(fetch.mock.calls.filter(([, o]) => o?.method === "POST")).toHaveLength(2));
  expect(
    JSON.parse(String(fetch.mock.calls.filter(([, o]) => o?.method === "POST")[1]?.[1]?.body)).skills,
  ).toEqual([]);
});

it("validates byte limits and exact commits, and displays server errors", async () => {
  const fetch = vi.fn(async (_url: string, options?: RequestInit) => ({
    ok: options?.method !== "POST",
    status: options?.method === "POST" ? 400 : 200,
    text: async () => "Skill directory missing at the pinned commit",
    json: async () => ({ agents: "guide", skills: [], machines: {} }),
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  const agents = await screen.findByLabelText("Fleet AGENTS.md");
  fireEvent.change(agents, { target: { value: "é".repeat(32769) } });
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  expect(screen.getByRole("status")).toHaveTextContent("65536 bytes");
  expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(false);
  fireEvent.change(agents, { target: { value: "valid" } });
  fireEvent.change(screen.getByLabelText("Folder name"), { target: { value: ".hidden" } });
  fireEvent.change(screen.getByLabelText("Repository URL"), { target: { value: "https://github.com/a/b" } });
  fireEvent.change(screen.getByLabelText("Commit SHA"), { target: { value: "a".repeat(40) } });
  expect(screen.getByRole("button", { name: "Add skill" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Folder name"), { target: { value: "valid" } });
  fireEvent.click(screen.getByRole("button", { name: "Add skill" }));
  fireEvent.change(screen.getByLabelText("Commit for valid"), { target: { value: "main" } });
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  expect(fetch.mock.calls.some(([, o]) => o?.method === "POST")).toBe(false);
  fireEvent.change(screen.getByLabelText("Commit for valid"), { target: { value: "a".repeat(40) } });
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  await screen.findByText("Skill directory missing at the pinned commit");
});
it("opens an empty editor with a warning when the saved configuration is invalid", async () => {
  let saved = false;
  const store_error = "Saved skills and instructions are invalid. Saving replaces them.";
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url: string, options?: RequestInit) => {
      if (options?.method === "POST") {
        if (!saved) return { ok: false, status: 500, text: async () => "Save failed" };
        return { ok: true, json: async () => ({}) };
      }
      return {
        ok: true,
        json: async () => ({
          agents: "",
          skills: [],
          machines: {},
          revision: "r",
          store_error: saved ? null : store_error,
        }),
      };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(store_error);
  expect(screen.getByLabelText("Fleet AGENTS.md")).toBeVisible();
  fireEvent.change(screen.getByLabelText("Fleet AGENTS.md"), { target: { value: "replacement" } });
  expect(screen.getByRole("alert")).toHaveTextContent(store_error);
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  await screen.findByText("Hub error 500");
  expect(screen.getByRole("alert")).toHaveTextContent(store_error);
  saved = true;
  fireEvent.click(screen.getByRole("button", { name: "Save skills and instructions" }));
  await screen.findByText("Saved. Offline machines sync when they reconnect.");
  expect(screen.queryByRole("alert")).toBeNull();
});

it("shows inline constraint explanation and specific disabled reasons for skill inputs", async () => {
  const fetch = vi.fn(async () => ({
    ok: true,
    json: async () => ({
      agents: "guide",
      revision: "rev-1",
      skills: [
        {
          name: "existing",
          repo: "https://github.com/a/b",
          subpath: "",
          commit: "a".repeat(40),
          enabled: true,
        },
      ],
      machines: {},
    }),
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Instructions />
    </QueryClientProvider>,
  );
  expect(
    await screen.findByText(/Must be an exact 40-character lowercase hexadecimal Git commit hash/),
  ).toBeVisible();
  const folderInput = screen.getByLabelText("Folder name");
  const repoInput = screen.getByLabelText("Repository URL");
  const commitInput = screen.getByLabelText("Commit SHA");

  // Initial state: missing folder name
  expect(screen.getByText("Enter a folder name.")).toBeVisible();
  expect(screen.getByRole("button", { name: "Add skill" })).toBeDisabled();

  // Duplicate folder name
  fireEvent.change(folderInput, { target: { value: "existing" } });
  expect(screen.getByText('Skill "existing" already exists in the list.')).toBeVisible();

  // Valid folder, missing repo
  fireEvent.change(folderInput, { target: { value: "my-skill" } });
  expect(screen.getByText("Enter a repository URL.")).toBeVisible();

  // Valid repo, missing commit
  fireEvent.change(repoInput, { target: { value: "https://github.com/foo/bar" } });
  expect(screen.getByText("Enter an exact 40-character lowercase hexadecimal commit SHA.")).toBeVisible();

  // Uppercase hex in commit
  fireEvent.change(commitInput, { target: { value: "A".repeat(40) } });
  expect(screen.getByText("Commit SHA must use lowercase letters (a–f).")).toBeVisible();
  expect(commitInput).toHaveAttribute("aria-invalid", "true");

  // Short commit
  fireEvent.change(commitInput, { target: { value: "abcdef" } });
  expect(screen.getByText(/Commit SHA must be exactly 40 characters/)).toBeVisible();

  // Non-hex / branch name
  fireEvent.change(commitInput, { target: { value: `main${"0".repeat(36)}` } });
  expect(screen.getByText(/Commit SHA must contain only hexadecimal characters/)).toBeVisible();

  // Existing skill with invalid commit shows alert
  fireEvent.change(screen.getByLabelText("Commit for existing"), { target: { value: "main" } });
  expect(
    screen.getByText("Must be an exact 40-character lowercase hex SHA. Branches or tags are not accepted."),
  ).toBeVisible();
});
