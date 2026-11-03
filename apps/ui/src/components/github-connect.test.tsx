import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { GitHubConnect } from "./github-connect";
afterEach(() => {
  cleanup();
  history.replaceState(null, "", "/");
  vi.unstubAllGlobals();
});
function view(status = { connection: "not connected", reason: "Create an App" }) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <GitHubConnect node="hub" status={status} />
    </QueryClientProvider>,
  );
}
it("builds a native POST form without browser credentials", async () => {
  const fetcher = vi.fn().mockResolvedValue({
    ok: true,
    json: async () => ({
      action: "https://github.com/settings/apps/new?state=random",
      manifest: { default_permissions: { contents: "write", metadata: "read" } },
    }),
  });
  vi.stubGlobal("fetch", fetcher);
  view();
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "my-org" } });
  fireEvent.click(screen.getByRole("button", { name: "Create GitHub App" }));
  const button = await screen.findByRole("button", { name: "Continue on GitHub" });
  expect(button.closest("form")).toHaveAttribute("method", "post");
  expect(button.closest("form")).toHaveAttribute(
    "action",
    "https://github.com/settings/apps/new?state=random",
  );
  expect(JSON.parse(fetcher.mock.calls[0]?.[1].body)).toEqual({ action: "start", organization: "my-org" });
});
it("consumes callback once and removes the code from browser history", async () => {
  history.replaceState(null, "", "/?github_callback=1&state=random&code=synthetic");
  const fetcher = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ status: "needs approval" }) });
  vi.stubGlobal("fetch", fetcher);
  view();
  await waitFor(() => expect(fetcher).toHaveBeenCalledTimes(1));
  expect(location.search).toBe("");
  expect(JSON.parse(fetcher.mock.calls[0]?.[1].body)).toEqual({
    action: "convert",
    state: "random",
    code: "synthetic",
  });
  expect(await screen.findByText(/Approve the host credential/)).toBeVisible();
});
it("offers passkey approval before installation", () => {
  view({ connection: "needs approval", reason: "Approve the App" });
  expect(screen.getByRole("link", { name: "Approve GitHub credential" })).toHaveAttribute(
    "href",
    "/approvals",
  );
  expect(screen.queryByRole("button", { name: "Create GitHub App" })).toBeNull();
});
it("directs installed repositories to workspace binding with passkey approval", () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <GitHubConnect
        node="hub"
        status={{
          connection: "installed",
          reason: "Choose a repository",
          install_url: "https://github.com/apps/test/installations/new",
          installations: [{ id: 1, repositories: [{ name: "owner/repo", default_branch: "main" }] }],
        }}
      />
    </QueryClientProvider>,
  );
  expect(screen.getByText(/owner\/repo/)).toBeVisible();
  expect(screen.getByText(/Connect a repository from a workspace on the hub/)).toBeVisible();
});

it("does not offer to overwrite a broken installed App", () => {
  view({ connection: "broken", reason: "Recover on the hub" });
  expect(screen.queryByRole("button", { name: "Create GitHub App" })).toBeNull();
  expect(screen.getByRole("button", { name: "Refresh after owner recovery on the hub" })).toBeVisible();
});

it("post-install callback refreshes once and removes callback parameters", async () => {
  history.replaceState(null, "", "/?github_installed=1");
  const fetch = vi
    .fn()
    .mockResolvedValue(new Response(JSON.stringify({ connection: "installed" }), { status: 200 }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <GitHubConnect
        node="hub"
        status={{
          reason: "Cached inventory",
          cache_age_seconds: 60,
          install_url: "https://github.com/apps/app/installations/new",
        }}
      />
    </QueryClientProvider>,
  );
  await waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
  expect(JSON.parse(String(fetch.mock.calls[0]?.[1]?.body))).toEqual({ action: "status" });
  expect(location.search).toBe("");
  expect(screen.getByText(/Inventory age: 60 seconds/)).toBeVisible();
  expect(screen.getByText(/deliberately lacks workflows permission/)).toBeVisible();
});
it("legacy setup shows migration guidance without inviting a second App", () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <GitHubConnect node="hub" status={{ connection: "legacy", reason: "Migrate existing App" }} />
    </QueryClientProvider>,
  );
  expect(screen.getByText(/migration runbook/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Create GitHub App" })).toBeNull();
});
