import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { WorkspaceAction } from "./workspace-action";

afterEach(() => vi.unstubAllGlobals());
const view = (state: string) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceAction node="hub" name="kjjk" state={state} />
    </QueryClientProvider>,
  );

test.each([524, 502, 503, 504, 500])("a %i response leaves the start result unknown", async (status) => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("<html>Cloudflare</html>", { status })));
  view("Stopped");
  fireEvent.click(screen.getByRole("button", { name: "Start workspace kjjk" }));
  const alert = await screen.findByRole("alert");
  await waitFor(() => expect(alert).toHaveTextContent("Workspace result unknown: it may still be starting."));
  expect(alert).not.toHaveTextContent("Cloudflare");
});

test("closed hub conflicts are shown as sent", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(new Response("This workspace is already running.", { status: 409 })),
  );
  view("Stopped");
  fireEvent.click(screen.getByRole("button", { name: "Start workspace kjjk" }));
  await waitFor(() =>
    expect(screen.getByRole("alert")).toHaveTextContent("This workspace is already running."),
  );
});

test("frozen and unknown states cannot be started or stopped", () => {
  for (const state of ["Frozen", "Error", ""]) {
    const { unmount } = view(state);
    expect(screen.getByRole("button")).toBeDisabled();
    unmount();
  }
});
