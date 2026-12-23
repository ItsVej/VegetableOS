import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { request } from "@/lib/api";
import { Entry } from "./entry";

const content = (
  <main>
    <h1>Canopy</h1>
    <nav aria-label="Main">
      <a href="#approvals">Approvals</a>
    </nav>
  </main>
);

function Feature({ path }: { path: string }) {
  useQuery({ queryKey: ["feature", path], queryFn: () => request("GET", path) });
  return content;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
for (const [owner, signed_in, heading] of [
  [false, false, "Welcome to your garden"],
  [true, false, "Sign in to Canopy"],
  [true, true, "Canopy"],
] as const) {
  it(`shows ${heading} without leaking dashboard requests before sign-in`, async () => {
    const fetch = vi.fn(async (path: string) => ({
      ok: true,
      json: async () => (path === "/auth/status" ? { owner, signed_in } : { attempts_left: 5 }),
    }));
    vi.stubGlobal("fetch", fetch);
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <Entry>{content}</Entry>
      </QueryClientProvider>,
    );
    expect(await screen.findByRole("heading", { name: heading })).toBeVisible();
    if (!signed_in) {
      expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(fetch.mock.calls.every(([path]) => ["/auth/status", "/auth/bootstrap"].includes(path))).toBe(
        true,
      );
      expect(screen.queryByText(/root-console/)).not.toBeInTheDocument();
    } else {
      expect(screen.getByRole("navigation", { name: "Main" })).toBeVisible();
    }
  });
}

it("offers a new passkey at the address that veg owner recover prints", async () => {
  window.history.replaceState(null, "", "/?new-passkey");
  let expired = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => ({
      ok: true,
      json: async () =>
        path === "/auth/status"
          ? { owner: true, signed_in: false }
          : expired
            ? { expired }
            : { attempts_left: 5 },
    })),
  );
  const show = () =>
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <Entry>{content}</Entry>
      </QueryClientProvider>,
    );
  show();
  expect(await screen.findByRole("heading", { name: "Make a new passkey" })).toBeVisible();
  expect(screen.getByText(/It replaces the passkey you lost/)).toHaveTextContent("veg owner recover");
  expect(await screen.findByText("5 attempts left")).toBeVisible();
  expect(screen.queryByText("Lost your setup code?")).not.toBeInTheDocument();
  cleanup();
  expired = true;
  show();
  expect(await screen.findByRole("alert")).toHaveTextContent("Run veg owner recover again");
  expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute("href", "/");
  cleanup();
  window.history.replaceState(null, "", "/");
  show();
  expect(await screen.findByRole("heading", { name: "Sign in to Canopy" })).toBeVisible();
});

it("keeps Home and its state mounted while the expired session is renewed", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({ ok: true, json: async () => [] })),
  );
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  client.setQueryData(["auth-status"], { owner: true, signed_in: true });
  render(
    <QueryClientProvider client={client}>
      <Entry>{content}</Entry>
    </QueryClientProvider>,
  );
  const heading = await screen.findByRole("heading", { name: "Canopy" });
  const home = screen.getByTestId("home");
  expect(home).not.toHaveAttribute("inert");
  const previous = screen.getByRole("link", { name: "Approvals" });
  previous.focus();
  expect(previous).toHaveFocus();
  act(() => client.setQueryData(["auth-status"], { owner: true, signed_in: false }));
  expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeVisible();
  expect(heading).toBeInTheDocument();
  expect(home).toHaveAttribute("inert");
  expect(screen.getByRole("button", { name: "Sign in with your passkey" })).toHaveFocus();
  expect(document.querySelectorAll("main")).toHaveLength(1);
  act(() => client.setQueryData(["auth-status"], { owner: true, signed_in: true }));
  expect(await screen.findByRole("heading", { name: "Canopy" })).toBe(heading);
  expect(heading.parentElement).toBeInTheDocument();
  expect(home).toBeInTheDocument();
  expect(home).not.toHaveAttribute("inert");
  await waitFor(() => expect(previous).toHaveFocus());
  expect(document.querySelectorAll("main")).toHaveLength(1);
});

it("stays on the dashboard when one feature is refused but the session is live", async () => {
  const fetch = vi.fn(async (path: string) =>
    path === "/auth/status"
      ? { ok: true, json: async () => ({ owner: true, signed_in: true }) }
      : { ok: false, status: 403, json: async () => ({}) },
  );
  vi.stubGlobal("fetch", fetch);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <Entry>
        <Feature path="/owner/adoption" />
      </Entry>
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "Canopy" })).toBeVisible();
  const statusCalls = () => fetch.mock.calls.filter(([path]) => path === "/auth/status").length;
  await waitFor(() => expect(statusCalls()).toBe(2));
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(statusCalls()).toBe(2);
  expect(screen.queryByRole("dialog", { name: "Sign in again" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Canopy" })).toBeVisible();
});

it("asks for the passkey again when a refusal comes from an expired session", async () => {
  let live = true;
  const fetch = vi.fn(async (path: string) => {
    if (path === "/auth/status") return { ok: true, json: async () => ({ owner: true, signed_in: live }) };
    live = false;
    return { ok: false, status: 403, json: async () => ({}) };
  });
  vi.stubGlobal("fetch", fetch);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <Entry>
        <Feature path="/owner/approvals" />
      </Entry>
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeVisible();
});

it("shares one status check across simultaneous refusals and adds none once signed out", async () => {
  let release: (() => void) | undefined;
  let live = true;
  let held = 0;
  const fetch = vi.fn(async (path: string) => {
    if (path !== "/auth/status") return { ok: false, status: 403, json: async () => ({}) };
    held += 1;
    // Hold the first re-check until both refusals have landed.
    if (held === 2) await new Promise<void>((resolve) => (release = resolve));
    return { ok: true, json: async () => ({ owner: true, signed_in: live }) };
  });
  vi.stubGlobal("fetch", fetch);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <Entry>
        <Feature path="/owner/adoption" />
        <Feature path="/owner/push" />
      </Entry>
    </QueryClientProvider>,
  );
  const statusCalls = () => fetch.mock.calls.filter(([path]) => path === "/auth/status").length;
  await waitFor(() => expect(fetch.mock.calls.filter(([path]) => path !== "/auth/status").length).toBe(2));
  await waitFor(() => expect(release).toBeDefined());
  live = false;
  release?.();
  expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeVisible();
  expect(statusCalls()).toBe(2);
  // Signed out: a further refusal must not trigger another status request.
  await act(() => client.refetchQueries({ queryKey: ["feature", "/owner/adoption"] }));
  expect(statusCalls()).toBe(2);
});

it("asks each question once when the owner signs in", async () => {
  // A machine answers one question per visit to the hub: a second round of the same questions
  // doubles the wait for the first screen.
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signIn").mockResolvedValue("AQ" as never);
  let signedIn = false;
  const asked: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      asked.push(path);
      return {
        ok: true,
        json: async () => (path === "/auth/status" ? { owner: true, signed_in: signedIn } : []),
      };
    }),
  );
  const { fireEvent } = await import("@testing-library/react");
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Entry>
        <Feature path="/owner/nodes" />
      </Entry>
    </QueryClientProvider>,
  );
  const button = await screen.findByRole("button", { name: "Sign in with your passkey" });
  signedIn = true;
  fireEvent.click(button);
  expect(await screen.findByRole("heading", { name: "Canopy" })).toBeVisible();
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  expect(asked.filter((path) => path === "/owner/nodes")).toHaveLength(1);
  vi.restoreAllMocks();
});
