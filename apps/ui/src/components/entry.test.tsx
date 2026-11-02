import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { Entry } from "./entry";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
for (const [owner, signed_in, heading] of [
  [false, false, "Welcome to your garden"],
  [true, false, "Welcome back"],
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
        <Entry />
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

it("keeps Home and its state mounted while the expired session is renewed", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({ ok: true, json: async () => [] })),
  );
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  client.setQueryData(["auth-status"], { owner: true, signed_in: true });
  render(
    <QueryClientProvider client={client}>
      <Entry />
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
