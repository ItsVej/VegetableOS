import { webcrypto } from "node:crypto";
import { hex, operationDigest } from "@/lib/approval";
import { suggestions, validSelection, verifyBatch } from "./-adopt";

vi.stubGlobal("crypto", webcrypto);
it("uses unused names first and keeps scoring model names last", () => {
  expect(suggestions(["Carrot"])[0]).toBe("Corn 🌽");
  expect(suggestions([]).slice(-3)).toEqual(["Pea 🫛", "Pepper 🌶️", "Pumpkin 🎃"]);
});
it("refuses changed selections and intercepted provisioning before signing", async () => {
  const fp = "a".repeat(64);
  const payload = JSON.stringify({
    node_credential: { node_id: `node-${fp.slice(0, 58)}` },
    owner_ssh_keys: ["public key"],
    hostname: "carrot",
  });
  const digest = hex(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(payload))),
  );
  const operation = {
    kind: "adopt",
    node: "batch",
    target: "fleet",
    parameters: { [fp]: digest },
    id: Array(32).fill(1),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  const batch = {
    operation,
    digest: hex(await operationDigest(operation)),
    machines: {
      [fp]: {
        fingerprint: fp,
        node_id: `node-${fp.slice(0, 58)}`,
        hostname: "carrot",
        name: "Carrot",
        model: "Laptop",
        disk_serial: "disk",
        owner_ssh_keys: ["public key"],
      },
    },
    envelope_sizes: { [fp]: 10000 },
  };
  await expect(verifyBatch(batch, [fp])).resolves.toBeUndefined();
  await expect(verifyBatch({ ...batch, envelope_sizes: { [fp]: 192001 } }, [fp])).rejects.toThrow("size");
  await expect(verifyBatch(batch, ["b".repeat(64)])).rejects.toThrow("selected");
  await expect(verifyBatch({ ...batch, machines: {} }, [fp])).rejects.toThrow("selected");
});

it("shows all machine states and requires fingerprint comparison before review", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, cleanup } = await import("@testing-library/react");
  const { Adoption } = await import("./-adopt");
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () =>
        ["Discovered", "Awaiting approval", "Ready", "Offline", "Delivering", "Delivered"].map(
          (state, i) => ({
            state,
            fingerprint: String(i).repeat(64),
            public_key: Array(32).fill(i),
            address: state === "Discovered" ? "192.168.1.2:4761" : null,
            model: "Laptop",
            disk_serial: `disk-${i}`,
            name: "",
          }),
        ),
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Adoption credentialId="AQ" />
    </QueryClientProvider>,
  );
  expect(await screen.findAllByText("Waiting for you")).toHaveLength(2);
  expect(screen.getByText("Ready")).toBeVisible();
  expect(screen.getByText("Offline")).toBeVisible();
  expect(screen.getByRole("button", { name: "Review selected machines" })).toBeDisabled();
  expect(screen.getByText(/Compare the full fingerprint/)).toBeVisible();
  expect(screen.getByText("disk-2")).not.toBeVisible();
  expect(screen.getAllByText("Waiting for the machine to check in")).toHaveLength(2);
  expect(screen.getAllByLabelText("Select this machine")).toHaveLength(2);
  cleanup();
  vi.unstubAllGlobals();
});

it("refuses oversized batches and invalid custom hostnames before approval", async () => {
  expect(validSelection({ a: "Carrot" })).toBe(true);
  expect(validSelection({ a: "my.host" })).toBe(false);
  expect(validSelection({ a: "Carrot", b: "carrot" })).toBe(false);
  expect(validSelection({ a: "Carrot" }, { b: "Carrot 🥕" })).toBe(false);
  const selection = Object.fromEntries(Array.from({ length: 1025 }, (_, i) => [String(i), "carrot"]));
  expect(validSelection(selection)).toBe(false);
  await expect(
    verifyBatch({ operation: { kind: "adopt" }, payloads: {} } as never, Object.keys(selection)),
  ).rejects.toThrow("selected");
});

it("shows pairing code length and allows revealing and hiding it", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, fireEvent, cleanup } = await import("@testing-library/react");
  const { Adoption } = await import("./-adopt");
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Adoption credentialId="AQ" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByText("Don’t see your machine? Enter a pairing code"));
  fireEvent.click(screen.getByText("Find a machine manually (typed-code fallback)"));
  const input = screen.getByLabelText("Pairing code from the console");
  fireEvent.change(input, { target: { value: "abcd ef01" } });
  expect(screen.getByText(/8\/64 characters/)).toBeVisible();
  expect(input).toHaveAttribute("type", "password");
  fireEvent.click(screen.getByRole("button", { name: "Show pairing code" }));
  expect(input).toHaveAttribute("type", "text");
  fireEvent.click(screen.getByRole("button", { name: "Hide pairing code" }));
  expect(input).toHaveAttribute("type", "password");
  cleanup();
  vi.unstubAllGlobals();
});

it("lists remaining uses, confirms revocation and announces an unknown credential refusal", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, fireEvent, cleanup } = await import("@testing-library/react");
  const { Adoption } = await import("./-adopt");
  const fetcher = vi.fn(async (path: string, init: RequestInit) => ({
    ok: init.method !== "POST",
    status: 404,
    json: async () =>
      path.endsWith("/credentials")
        ? [{ id: "stick", short_id: "stick", expires: 2000000000, cap: 3, remaining: 2, revoked: false }]
        : [],
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Adoption credentialId="AQ" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByText("Don’t see your machine? Enter a pairing code"));
  fireEvent.click(screen.getByText("Retire an installation stick"));
  expect(await screen.findByText(/2 uses left out of 3/)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Revoke stick" }));
  expect(fetcher.mock.calls.filter(([, init]) => init.method === "POST")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Confirm revoke" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("no longer exists");
  expect(screen.queryByText("Remaining uses revoked. Existing machines are unchanged.")).toBeNull();
  cleanup();
  vi.unstubAllGlobals();
});

it("shows each machine's console delivery result", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, fireEvent, cleanup } = await import("@testing-library/react");
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({} as never);
  const { Adoption } = await import("./-adopt");
  const fps = ["a".repeat(64), "b".repeat(64), "d".repeat(64)];
  const machines = fps.map((fingerprint, i) => ({
    fingerprint,
    public_key: [],
    state: "Discovered",
    model: "Laptop",
    disk_serial: `disk-${i}`,
    name: "",
    address: `192.168.1.${i + 2}:4761`,
  }));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => ({
      ok: true,
      json: async () => {
        if (path.endsWith("/credentials")) return [];
        if (path.endsWith("/prepare"))
          return {
            operation: {
              kind: "adopt",
              node: "batch",
              target: "fleet",
              parameters: Object.fromEntries(fps.map((fp) => [fp, "c".repeat(64)])),
              id: Array(32).fill(1),
              expires: 2000000000,
            },
            digest: "digest",
            envelope_sizes: Object.fromEntries(fps.map((fp) => [fp, 10000])),
            machines: Object.fromEntries(
              machines.map((m, i) => [
                m.fingerprint,
                {
                  ...m,
                  hostname: ["carrot", "corn", "garlic"][i],
                  node_id: `node-${m.fingerprint.slice(0, 58)}`,
                  owner_ssh_keys: [],
                },
              ]),
            ),
          };
        if (path.endsWith("/deliver")) {
          // The hub keeps an unknown-outcome machine Delivering.
          if (machines[2]) machines[2].state = "Delivering";
          return {
            results: {
              [fps[0] ?? ""]: { status: "failed", reason: "Machine rejected the delivery" },
              [fps[1] ?? ""]: { status: "delivered" },
              [fps[2] ?? ""]: { status: "unknown" },
            },
          };
        }
        return machines.map((m) => ({ ...m }));
      },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Adoption credentialId="AQ" />
    </QueryClientProvider>,
  );
  const selections = await screen.findAllByLabelText("Select this machine");
  for (const selection of selections) fireEvent.click(selection);
  const inputs = screen.getAllByLabelText("Name it");
  fireEvent.change(inputs[0] as HTMLElement, { target: { value: "Carrot" } });
  fireEvent.change(inputs[1] as HTMLElement, { target: { value: "Corn" } });
  fireEvent.change(inputs[2] as HTMLElement, { target: { value: "Garlic" } });
  for (const input of screen.getAllByLabelText("I compared this fingerprint with the machine’s console"))
    fireEvent.click(input);
  for (const input of screen.getAllByLabelText("Pairing code from the console"))
    fireEvent.change(input, { target: { value: "ab".repeat(32) } });
  fireEvent.click(screen.getByRole("button", { name: "Review selected machines" }));
  fireEvent.click(await screen.findByRole("button", { name: "Approve with passkey" }));
  expect(await screen.findByText("Delivery failed: Machine rejected the delivery")).toBeVisible();
  expect(screen.getByText("Approval delivered. Waiting for the machine to check in")).toBeVisible();
  expect(await screen.findByText(/Sent, but no reply came back/)).toBeVisible();
  // The result replaces the generic waiting line rather than repeating it.
  expect(screen.queryByText("Waiting for the machine to check in")).toBeNull();
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("explains a hub installed without a fleet profile instead of an alert", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, cleanup } = await import("@testing-library/react");
  const { Adoption } = await import("./-adopt");
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 404, json: async () => ({}) }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Adoption credentialId="AQ" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Adding machines isn’t set up on this hub/)).toBeVisible();
  expect(screen.queryByText("Machine list unavailable. Adoption remains blocked.")).toBeNull();
  cleanup();
  vi.unstubAllGlobals();
});
