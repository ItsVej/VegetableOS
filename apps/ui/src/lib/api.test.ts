import { ApiError, request } from "./api";

afterEach(() => vi.unstubAllGlobals());
it("preserves workspace refusal messages and status", async () => {
  const message = "The configured model broker is unreachable. Start veg-broker.service before continuing.";
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(message, { status: 409 })));
  const error = await request("POST", "/owner/nodes/hub/workspaces", {}).catch((e: unknown) => e);
  expect(error).toBeInstanceOf(ApiError);
  expect(error).toMatchObject({ status: 409, message });
});
it("does not expose arbitrary diagnostic bodies from other routes", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("private /internal/path", { status: 500 })));
  await expect(request("POST", "/owner/nodes/hub/thaw")).rejects.toThrow("Hub error 500");
});

it.each([401, 403, 422, 429, 502])("hides non-refusal workspace responses (%s)", async (status) => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(new Response("<html>Access or diagnostic</html>", { status })),
  );
  await expect(request("POST", "/owner/nodes/hub/workspaces", {})).rejects.toThrow(`Hub error ${status}`);
});

it("shows the closed approval failure supplied by the hub", async () => {
  const message = "The workspace could not be created: the approval expired. Create it again.";
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(message, { status: 409 })));
  await expect(request("POST", "/owner/approvals", {})).rejects.toThrow(message);
});

it("explains unconfirmed approvals without exposing non-409 diagnostic bodies", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("private /internal/path", { status: 502 })));
  await expect(request("POST", "/owner/approvals", {})).rejects.toThrow(
    "The machine did not confirm the result. Check its state before creating another request.",
  );
});

it("carries node refusals for system replacement and recovery", async () => {
  const message = "workspace has active task bindings; stop tasks or force template refresh";
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(message, { status: 409 })),
  );
  await expect(request("POST", "/owner/updates/packages", {})).rejects.toThrow(message);
  await expect(request("POST", "/owner/nodes/hub/workspaces/demo/restore", {})).rejects.toThrow(message);
});
