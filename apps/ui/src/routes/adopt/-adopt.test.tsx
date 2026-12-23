import { webcrypto } from "node:crypto";
import { hex, operationDigest } from "@/lib/approval";
import { suggestions, validSelection, verifyBatch } from "./-adopt";

vi.stubGlobal("crypto", webcrypto);
afterEach(async () => (await import("@testing-library/react")).cleanup());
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

it("shows only machines on their way in, and asks for the fingerprint before the passkey", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, fireEvent, cleanup } = await import("@testing-library/react");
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
  expect(await screen.findAllByRole("heading", { name: "Laptop wants to join" })).toHaveLength(2);
  // Machines that are already in the garden are on the list above, not here.
  const fingerprints = Array.from(document.querySelectorAll("code.fingerprint"));
  // The whole fingerprint is on the card, not behind a disclosure.
  expect(fingerprints.map((code) => code.textContent)).toEqual(["0".repeat(64), "1".repeat(64)]);
  for (const code of fingerprints) expect(code).toBeVisible();
  expect(screen.getAllByText(/Compare this fingerprint with the one on its screen/)).toHaveLength(2);
  expect(screen.getByText("disk-1")).not.toBeVisible();
  const approve = screen.getByRole("button", { name: "Approve with passkey" });
  expect(approve).toBeDisabled();
  // A machine found on the network also needs the code from its screen; one from the stick does not.
  const same = screen.getAllByLabelText("The fingerprint on its screen is the same");
  fireEvent.click(same[0] as HTMLElement);
  expect(approve).toBeDisabled();
  fireEvent.change(screen.getAllByLabelText("Pairing code from its screen")[0] as HTMLElement, {
    target: { value: "ab".repeat(32) },
  });
  expect(approve).toBeEnabled();
  fireEvent.click(same[0] as HTMLElement);
  fireEvent.click(same[1] as HTMLElement);
  expect(approve).toBeEnabled();
  fireEvent.click(same[0] as HTMLElement);
  expect(screen.getByRole("button", { name: "Approve 2 machines with passkey" })).toBeEnabled();
  expect(screen.getAllByText("Joining…")).toHaveLength(2);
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
  fireEvent.click(screen.getByText("Don’t see your machine?"));
  fireEvent.click(screen.getByText("Find it by its address"));
  const input = screen.getByLabelText("Pairing code from its screen");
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
  fireEvent.click(screen.getByText("Don’t see your machine?"));
  fireEvent.click(screen.getByText("Retire an installation stick"));
  expect(await screen.findByText(/2 of 3 uses left/)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Revoke stick" }));
  expect(fetcher.mock.calls.filter(([, init]) => init.method === "POST")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Confirm revoke" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("no longer known to your hub");
  expect(screen.queryByText("Remaining uses revoked. Existing machines are unchanged.")).toBeNull();
  cleanup();
  vi.unstubAllGlobals();
});

it("approves several machines with one press and shows each machine's result", async () => {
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
          if (machines[1]) machines[1].state = "Delivered";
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
  for (const input of await screen.findAllByLabelText("The fingerprint on its screen is the same"))
    fireEvent.click(input);
  // Each machine is offered a name of its own.
  expect(screen.getAllByLabelText("Name").map((input) => (input as HTMLSelectElement).value)).toEqual([
    "Carrot",
    "Corn",
    "Aubergine",
  ]);
  fireEvent.change(screen.getAllByLabelText("Name")[2] as HTMLElement, { target: { value: "Garlic" } });
  for (const input of screen.getAllByLabelText("Pairing code from its screen").slice(0, 3))
    fireEvent.change(input, { target: { value: "ab".repeat(32) } });
  fireEvent.click(screen.getByRole("button", { name: "Approve 3 machines with passkey" }));
  expect(await screen.findByText("Could not add this machine: Machine rejected the delivery")).toBeVisible();
  expect(await screen.findByText(/Sent, but no answer came back/)).toBeVisible();
  // The one that took the approval is on its way in.
  expect(screen.getByText("Joining…")).toBeVisible();
  expect(passkey.signOperation).toHaveBeenCalledTimes(1);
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
  expect(await screen.findByText(/This hub was installed for a single machine/)).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
  cleanup();
  vi.unstubAllGlobals();
});

it("lets in the machine from the command's link with one press, and only that one", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, fireEvent, cleanup, waitFor } = await import("@testing-library/react");
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({} as never);
  const { Adoption } = await import("./-adopt");
  const [kept, seen] = ["a".repeat(64), "b".repeat(64)];
  const row = { public_key: [], name: "", model: "sorrel-desk (inside Tumbleweed)" };
  const machines = [
    {
      ...row,
      fingerprint: kept,
      state: "Awaiting approval",
      disk_serial: "VEGPC-3F9C2A771B04",
      address: null,
    },
    { ...row, fingerprint: seen, state: "Discovered", disk_serial: "disk-2", address: "192.0.2.50:4761" },
  ];
  const sent: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: { body?: string }) => ({
      ok: true,
      json: async () => {
        if (path.endsWith("/credentials")) return [];
        if (path.endsWith("/prepare")) {
          sent.push(JSON.parse(init?.body ?? "{}"));
          return {
            operation: {
              kind: "adopt",
              node: "batch",
              target: "fleet",
              parameters: { [kept as string]: "c".repeat(64) },
              id: Array(32).fill(1),
              expires: 2000000000,
            },
            digest: "digest",
            envelope_sizes: { [kept as string]: 10000 },
            machines: {
              [kept as string]: {
                ...machines[0],
                hostname: "carrot",
                node_id: `node-${kept?.slice(0, 58)}`,
                owner_ssh_keys: [],
              },
            },
          };
        }
        if (path.endsWith("/deliver")) return { results: { [kept as string]: { status: "delivered" } } };
        return machines;
      },
    })),
  );
  history.replaceState(null, "", `/machines#join=${kept}`);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Adoption credentialId="AQ" />
    </QueryClientProvider>,
  );
  expect(
    await screen.findByText("This is the machine your command just set up. Its fingerprint matches."),
  ).toBeVisible();
  // The link vouches for one machine. The other still has its box to tick, and stays out.
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
  expect(passkey.signOperation).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(passkey.signOperation).toHaveBeenCalledTimes(1));
  expect(sent).toEqual([{ machines: { [kept as string]: "Carrot" } }]);
  // The link is spent: a reload does not vouch for anything again.
  await waitFor(() => expect(location.hash).toBe(""));
  cleanup();
  history.replaceState(null, "", "/");
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("says a machine is already in when its link is opened again, and takes a link that arrives later", async () => {
  const { QueryClient, QueryClientProvider } = await import("@tanstack/react-query");
  const { render, screen, act, cleanup, waitFor } = await import("@testing-library/react");
  const { Adoption } = await import("./-adopt");
  const [joined, fresh] = ["a".repeat(64), "c".repeat(64)];
  const row = { public_key: [], model: "sorrel-desk (inside Tumbleweed)", address: null };
  const machines = [
    { ...row, fingerprint: joined, name: "Corn", state: "Ready", disk_serial: "VEGPC-3F9C2A771B04" },
    { ...row, fingerprint: fresh, name: "", state: "Awaiting approval", disk_serial: "VEGPC-77AA2A771B05" },
  ];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => ({
      ok: true,
      json: async () => (path.endsWith("/credentials") ? [] : machines),
    })),
  );
  history.replaceState(null, "", `/machines#join=${joined}`);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Adoption credentialId="AQ" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Corn is already in your garden.")).toBeVisible();
  // The link is spent, so nothing waits on it any more.
  await waitFor(() => expect(location.hash).toBe(""));
  expect(screen.queryByText(/Waiting for the machine from your link/)).toBeNull();
  expect(screen.queryByText(/Its fingerprint matches/)).toBeNull();
  // The owner pastes the next link into the tab that is already open.
  act(() => {
    history.replaceState(null, "", `/machines#join=${fresh}`);
    window.dispatchEvent(new HashChangeEvent("hashchange"));
  });
  expect(
    await screen.findByText("This is the machine your command just set up. Its fingerprint matches."),
  ).toBeVisible();
  cleanup();
  history.replaceState(null, "", "/");
  vi.unstubAllGlobals();
});
