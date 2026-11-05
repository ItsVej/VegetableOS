import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { UpdateBadge, Updates, updateStatus } from "./updates";

it("prepares a batch only for selected machines and sends no assertion", async () => {
  const fetch = vi.fn(async (_path: string, options?: RequestInit) => ({
    ok: true,
    json: async () =>
      options?.method === "POST"
        ? {}
        : [
            {
              node: "node-a",
              name: "XPS",
              result: {
                current_version: "v1",
                available: true,
                checked_at: 1,
                target: { version: "v2", image_digest: `sha256:${"a".repeat(64)}` },
                progress: { state: "available" },
              },
            },
            {
              node: "node-b",
              name: "Broccoli",
              result: {
                current_version: "v1",
                available: true,
                target: { version: "v2" },
                progress: { state: "available" },
              },
            },
          ],
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Updates />
    </QueryClientProvider>,
  );
  expect(await screen.findByLabelText("XPS")).toBeChecked();
  fireEvent.click(screen.getByText("Choose machines"));
  fireEvent.click(screen.getByLabelText("Broccoli"));
  expect(screen.getByRole("button", { name: "Update selected machines" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: "Update selected machines" }));
  await waitFor(() =>
    expect(fetch.mock.calls.some(([url, opts]) => url === "/owner/updates" && opts?.method === "POST")).toBe(
      true,
    ),
  );
  const call = fetch.mock.calls.find(([, opts]) => opts?.method === "POST");
  expect(JSON.parse(String(call?.[1]?.body))).toEqual({ nodes: ["node-a"] });
  expect(await screen.findByText(/Ready to review/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Review update approval →" })).toHaveAttribute(
    "href",
    "/settings/approvals",
  );
});

it("shows release availability and lifecycle outcomes without raw available progress", () => {
  const result = {
    available: true,
    target: { version: "v2" },
    progress: { state: "available" },
  } as Parameters<typeof updateStatus>[0];
  expect(updateStatus(result)).toBe("Update available v2");
  for (const [state, label] of Object.entries({
    staged: "Staged",
    restarting: "Restarting",
    healthy: "Healthy",
    rolled_back: "Rolled back",
    failed: "Failed",
  })) {
    expect(updateStatus({ ...result, progress: { state } })).toBe(label);
  }
  expect(updateStatus({ ...result, available: false })).toBe("Up to date");
  expect(updateStatus({ ...result, available: false, reason: "already installed" })).toBe("Up to date");
  for (const state of ["available", "healthy"]) {
    expect(
      updateStatus({
        ...result,
        available: false,
        reason: "older than the installed release",
        progress: { state },
      }),
    ).toBe("older than the installed release");
  }
});

it("shows stopped rollout errors and prevents selecting a kept staged image", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      json: async () => [
        {
          node: "node-a",
          name: "Carrot",
          result: {
            current_version: "v1",
            available: true,
            target: { version: "v2" },
            progress: { state: "undo_failed", error: "Inspect staged deployment" },
            rollout: { state: "failed", error: "UNDO FAILED on Carrot" },
          },
        },
      ],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <>
        <UpdateBadge />
        <Updates />
      </>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Needs inspection: staged image kept")).toBeVisible();
  expect(screen.getByText("Rollout: stopped")).toBeVisible();
  expect(screen.getAllByText(/^Rollout:/)).toHaveLength(1);
  expect(screen.getByText("UNDO FAILED on Carrot")).toBeVisible();
  expect(screen.getByText("Inspect staged deployment")).toBeVisible();
  expect(screen.queryByText("Choose machines")).toBeNull();
  expect(screen.queryByText("Update available")).toBeNull();
  expect(screen.queryByRole("button", { name: "Update all machines" })).toBeNull();
  expect(screen.queryByText(/All machines are up to date/)).toBeNull();
});

it.each([false, true])("distinguishes current machines from a failed check (%s)", async (failed) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      json: async () => [
        {
          node: "one",
          name: "Basil",
          ...(failed
            ? { error: "Machine unreachable" }
            : { result: { current_version: "3.5.0", available: false, progress: { state: "healthy" } } }),
        },
      ],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <UpdateBadge />
      <Updates />
    </QueryClientProvider>,
  );
  if (failed) {
    expect(await screen.findByText("Machine unreachable")).toBeVisible();
    expect(screen.queryByText(/All machines are up to date/)).toBeNull();
  } else expect(await screen.findByText("All machines are up to date (version 3.5.0)")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Update all machines" })).toBeNull();
  expect(screen.queryByText("Choose machines")).toBeNull();
  expect(screen.queryByText("Update available")).toBeNull();
});

it("shows a refusal reason instead of the fleet up-to-date summary", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      json: async () => [
        {
          node: "node-a",
          name: "XPS",
          result: {
            current_version: "v0.1.0-beta.10",
            available: false,
            reason: "older than the installed release",
            checked_at: 1,
            target: { version: "v0.1.0-beta.2" },
            progress: { state: "healthy" },
          },
        },
      ],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Updates />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("older than the installed release")).toBeVisible();
  expect(screen.queryByText(/All machines are up to date/)).not.toBeInTheDocument();
});
