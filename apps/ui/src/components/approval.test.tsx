import { webcrypto } from "node:crypto";
import { readFileSync } from "node:fs";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import axe from "axe-core";
import { ApiError, type Pending } from "@/lib/api";
import { hex, operationDigest, verifiedChallenge } from "@/lib/approval";
import { affectedResourceLink, ApprovalScreen } from "./approval";
import { frostReport, Panic } from "./panic";

vi.stubGlobal("crypto", webcrypto);
const hostile = '<img src=x onerror="alert(1)"><script>alert(1)</script>';
const op = {
  kind: "thaw",
  node: "node-a",
  target: "node",
  parameters: { reason: hostile },
  id: Array(32).fill(1),
  expires: Math.floor(Date.now() / 1000) + 300,
};
async function pending(): Promise<Pending> {
  return { operation: op, digest: hex(await operationDigest(op)) };
}
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  window.localStorage.clear();
});
it("renders canonical fields and hostile strings inert", async () => {
  const value = await pending();
  const { container } = render(<ApprovalScreen pending={value} credentialId="AQ" submit={vi.fn()} />);
  fireEvent.click(screen.getByText("Technical details"));
  expect(screen.getAllByText("node-a")[0]).toBeVisible();
  expect(await screen.findByText(value.digest)).toBeVisible();
  expect(container.querySelector("img,script")).toBeNull();
  expect((await axe.run(container, { rules: { "color-contrast": { enabled: false } } })).violations).toEqual(
    [],
  );
});
it("refuses a digest mismatch before credentials or relay", async () => {
  const submit = vi.fn();
  const get = vi.fn();
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { get } });
  render(
    <ApprovalScreen
      pending={{ ...(await pending()), digest: "0".repeat(64) }}
      credentialId="AQ"
      submit={submit}
    />,
  );
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.getByRole("alert")).toHaveTextContent("Digest mismatch");
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  expect(await screen.findByText(/^Error: Digest mismatch/)).toBeVisible();
  expect(get).not.toHaveBeenCalled();
  expect(submit).not.toHaveBeenCalled();
});
it("requires a fresh canonical thaw challenge and rejects changed fields and expiry", async () => {
  const value = await pending();
  await expect(verifiedChallenge(value)).resolves.toHaveLength(32);
  await expect(verifiedChallenge({ ...value, operation: { ...op, target: "other" } })).rejects.toThrow(
    "Digest mismatch",
  );
  const expired = { ...op, expires: 1 };
  await expect(
    verifiedChallenge({ operation: expired, digest: hex(await operationDigest(expired)) }),
  ).rejects.toThrow("expired");
});
it("matches the Rust encoding fixture including UTF-8 key ordering", async () => {
  const vectors = JSON.parse(readFileSync("../../crates/veg-common/fixtures/operation-digests.json", "utf8"));
  for (const vector of vectors) expect(hex(await operationDigest(vector.operation))).toBe(vector.digest);
});
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.setAttribute("open", "");
    this.querySelector("button")?.focus();
  };
  HTMLDialogElement.prototype.close = function () {
    this.removeAttribute("open");
  };
});
it("panic is one-way and requires confirmation; cancellation restores focus", async () => {
  const run = vi.fn().mockResolvedValue({ contained: true });
  render(<Panic run={run} />);
  const trigger = screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!;
  fireEvent.click(trigger);
  expect(run).not.toHaveBeenCalled();
  expect(screen.getByRole("alertdialog")).toHaveTextContent("Thawing needs your passkey");
  expect(screen.getByRole("alertdialog")).toHaveTextContent(
    "After thawing, stop and start each workspace so its agents can use your models again.",
  );
  await waitFor(() => expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus());
  fireEvent.keyDown(screen.getByRole("button", { name: "Cancel" }), { key: "Tab", shiftKey: true });
  expect(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!).toHaveFocus();
  fireEvent.keyDown(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!, { key: "Tab" });
  expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(trigger).toHaveFocus());
  fireEvent.click(trigger);
  fireEvent.click(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!);
  await waitFor(() => expect(run).toHaveBeenCalledOnce());
  expect(await screen.findByRole("status")).toHaveTextContent("Every machine is frosted.");
  expect(screen.getByRole("status")).toHaveFocus();
});

it("names which machines froze and which did not when one is offline", async () => {
  // The hub's answer to a frost that did not reach every machine: 503, one row per machine.
  const body = JSON.stringify([
    { node: "node-a", result: { status: "frozen", egress: "dropped", tokens: "revoked" } },
    { node: "node-b", result: { status: "frozen", egress: "dropped", tokens: "revoked" } },
    { node: "node-c", error: "node is offline" },
  ]);
  const names: Record<string, string> = { "node-a": "Carrot", "node-b": "Pumpkin", "node-c": "Garlic" };
  const run = vi.fn().mockRejectedValue(new ApiError(503, body));
  render(<Panic run={run} nameOf={(node) => names[node] ?? node} />);
  fireEvent.click(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!);
  fireEvent.click(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!);
  const said = await screen.findByRole("alert");
  expect(said).toHaveTextContent(
    "Frosted Carrot and Pumpkin. Garlic did not confirm: it is offline. Frost it again when it answers.",
  );
  expect(said).not.toHaveTextContent(/503|node-c|Error/);
  // It stays until the owner has read it.
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByRole("alert")).toBeNull();
});

it("tells the owner to frost again, not to wait for, a machine that answered without confirming", async () => {
  // "node refused operation" is how the hub passes on a machine whose frost was incomplete.
  const report = (rows: unknown[]) =>
    frostReport(
      new ApiError(503, JSON.stringify(rows)),
      (node) => ({ a: "Carrot", b: "Pumpkin", c: "Garlic" })[node]!,
    );
  const frozen = { status: "frozen", egress: "dropped", tokens: "revoked" };
  expect(
    report([
      { node: "a", result: frozen },
      { node: "b", error: "node refused operation" },
    ]),
  ).toBe(
    // The machine calls itself frosted before it has stopped anything: the label proves nothing.
    "Frosted Carrot. Pumpkin did not confirm that everything stopped. Agents may still be running there, even if it shows Frosted. Frost it again now.",
  );
  // One that answered and one that is offline are told apart.
  expect(
    report([
      { node: "a", result: frozen },
      { node: "b", error: "node refused operation" },
      { node: "c", error: "node is offline" },
    ]),
  ).toBe(
    "Frosted Carrot. Pumpkin did not confirm that everything stopped. Agents may still be running there, even if it shows Frosted. Frost it again now. Garlic did not confirm: it is offline. Frost it again when it answers.",
  );
  expect(
    report([
      { node: "a", error: "timeout" },
      { node: "b", error: "node refused operation" },
    ]),
  ).toBe(
    "No machine confirmed the frost. Carrot and Pumpkin did not confirm that everything stopped. Agents may still be running there, even if they show Frosted. Frost them again now.",
  );
});

it("links a delivered approval to a place that exists", () => {
  const name = (node: string) => ({ "node-a": "Carrot" })[node] ?? node;
  // One machine: its own sheet, by the owner's name for it.
  expect(affectedResourceLink(op, name)).toEqual({ href: "/machines#machine-node-a", label: "Open Carrot" });
  // An update names no single machine, and a removed machine has no sheet left.
  for (const made of [
    { ...op, kind: "os-update", node: "batch", target: "fleet" },
    { ...op, kind: "remove-machine" },
    { ...op, node: "" },
  ])
    expect(affectedResourceLink(made, name)).toEqual({ href: "/machines", label: "Open Machines" });
});

it("says nothing it does not know when a frost fails without a report", async () => {
  for (const error of [
    new ApiError(503),
    new ApiError(503, "<html>Service unavailable</html>"),
    new Error("x"),
  ]) {
    const view = render(<Panic run={vi.fn().mockRejectedValue(error)} />);
    fireEvent.click(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!);
    fireEvent.click(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /^Canopy could not confirm the frost\. Agents may still be running, even on machines that show Frosted\. Frost everything again now\. Dismiss$/,
    );
    view.unmount();
  }
});

it("lets go of its success once the machines' own labels say it", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    render(<Panic run={vi.fn().mockResolvedValue([])} />);
    fireEvent.click(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!);
    fireEvent.click(screen.getAllByRole("button", { name: /^Frost everything/ }).at(-1)!);
    expect(await screen.findByRole("status")).toHaveTextContent("Every machine is frosted.");
    await act(() => vi.advanceTimersByTimeAsync(10_100));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  } finally {
    vi.useRealTimers();
  }
});

it("delivers thaw only after signing its canonical operation", async () => {
  const passkey = await import("@/lib/passkey");
  const sign = vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "pinned",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AA", authenticatorData: "AA", signature: "AA", userHandle: null },
  });
  const submit = vi.fn().mockResolvedValue({ thawed: true });
  const value = await pending();
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={submit} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(submit).toHaveBeenCalledOnce());
  expect(sign).toHaveBeenCalledWith(value, "AQ");
  expect(screen.getByRole("status")).toHaveTextContent("Approval delivered");
});

it("makes bidi, zero-width, controls and separators visible without changing the digest", async () => {
  const operation = {
    ...op,
    target: "repo\u202Etxt\u200B",
    parameters: { "key\u2066": "a\uFEFFb\u0001\u2028\u2065" },
  };
  const digest = hex(await operationDigest(operation));
  render(<ApprovalScreen pending={{ operation, digest }} credentialId="AQ" submit={vi.fn()} />);
  expect(screen.getByRole("note")).toHaveTextContent("invisible");
  expect(screen.getAllByText(/repo\\u\{202E\}txt\\u\{200B\}/)[0]).toBeVisible();
  expect(screen.getAllByText(/a\\u\{FEFF\}b\\u\{0001\}\\u\{2028\}\\u\{2065\}/)[0]).toBeVisible();
  fireEvent.click(screen.getByText("Technical details"));
  expect(await screen.findByText(digest)).toBeVisible();
});

it.each([
  [
    "non-ASCII spaces",
    "\u00A0\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200A\u202F\u205F\u3000",
  ],
  ["Hangul fillers", "\u115F\u1160\u3164\uFFA0"],
  ["braille blank", "\u2800"],
  ["variation selectors", "\uFE00\uFE0F\u{E0100}\u{E01EF}"],
  ["combining marks", "\u0338\u{1D185}"],
])("escapes %s in values with a warning and preserves signed bytes", async (_label, chars) => {
  const operation = { ...op, parameters: { value: `a${chars}b` } };
  const digest = hex(await operationDigest(operation));
  render(<ApprovalScreen pending={{ operation, digest }} credentialId="AQ" submit={vi.fn()} />);
  const escaped = Array.from(
    chars,
    (c) => `\\u{${c.codePointAt(0)?.toString(16).toUpperCase().padStart(4, "0")}}`,
  ).join("");
  expect(screen.getByText(`value: a${escaped}b`)).toBeVisible();
  expect(screen.getByRole("note")).toHaveTextContent("Warning");
  fireEvent.click(screen.getByText("Technical details"));
  expect(await screen.findByText(digest)).toBeVisible();
  expect(hex(await operationDigest(operation))).toBe(digest);
});

it("escapes every non-printable-ASCII identifier but preserves ordinary Unicode values", async () => {
  const { visibleText } = await import("@/lib/approval");
  for (const char of ["\u001F", "\u007F", "é", "\u{1F331}"]) {
    expect(visibleText(char, true)).toMatch(/^\\u\{[A-F0-9]+\}$/);
  }
  expect(visibleText(" !~", true)).toBe(" !~");
  const operation = { ...op, kind: "thawé", node: "node-é", target: "repo-é", parameters: { keyé: "café" } };
  const digest = hex(await operationDigest(operation));
  render(<ApprovalScreen pending={{ operation, digest }} credentialId="AQ" submit={vi.fn()} />);
  const summary = document.querySelector(".change-summary")!;
  for (const value of ["thaw\\u{00E9}", "repo-\\u{00E9}", "key\\u{00E9}", "café"])
    expect(summary).toHaveTextContent(value);
  expect(screen.getAllByText("node-\\u{00E9}")[0]).toBeVisible();
  expect(screen.getByRole("note")).toBeVisible();
  fireEvent.click(screen.getByText("Technical details"));
  expect(await screen.findByText(digest)).toBeVisible();
});

it("shows raw expiry, local time and a refreshing remaining-minute count", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
  try {
    vi.setSystemTime(new Date("2026-11-01T12:00:00Z"));
    const operation = { ...op, expires: Date.now() / 1000 + 300 };
    const { act } = await import("@testing-library/react");
    const { unmount } = render(
      <ApprovalScreen
        pending={{ operation, digest: hex(await operationDigest(operation)) }}
        credentialId="AQ"
        submit={vi.fn()}
      />,
    );
    const expiry = screen.getByText(/minutes remaining/);
    expect(expiry).toHaveTextContent(String(operation.expires));
    expect(expiry).toHaveTextContent(new Date(operation.expires * 1000).toLocaleString());
    expect(expiry).toHaveTextContent("5.0 minutes remaining");
    act(() => vi.advanceTimersByTime(60000));
    expect(expiry).toHaveTextContent("4.0 minutes remaining");
    act(() => vi.advanceTimersByTime(300000));
    expect(screen.getByRole("status")).toHaveTextContent("This request expired");
    expect(screen.getByRole("link", { name: "Open node-a" })).toHaveAttribute(
      "href",
      "/machines#machine-node-a",
    );
    expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
    unmount();
  } finally {
    vi.useRealTimers();
  }
});
it("renders the complete node change-set diff and binds every field to the challenge", async () => {
  const diff = JSON.stringify({
    recipe: "rakazo",
    recipe_digest: "a".repeat(64),
    egress: ["exp.host:443"],
    egress_expires_utc: 1800000000,
    ports: [8080],
    credential_types: ["broker-task-token"],
    skills: [],
  });
  const operation = { ...op, kind: "change-set", target: "bot", parameters: { canonical_diff: diff } };
  const value = { operation, digest: hex(await operationDigest(operation)) };
  const { container } = render(<ApprovalScreen pending={value} credentialId="AQ" submit={vi.fn()} />);
  fireEvent.click(screen.getByText("Technical details"));
  expect(container.textContent).toContain(diff);
  expect(container.textContent).toContain("Allows outgoing traffic to exp.host:443 until");
  expect(container.textContent).toContain("Existing shorter grants are kept");
  await expect(verifiedChallenge(value)).resolves.toHaveLength(32);
  await expect(
    verifiedChallenge({
      ...value,
      operation: { ...operation, parameters: { canonical_diff: diff.replace("8080", "22") } },
    }),
  ).rejects.toThrow("Digest mismatch");
});
it("shows the new owner RP ID and origin before rotation", async () => {
  const operation = {
    ...op,
    kind: "rotate-owner",
    target: "owner",
    parameters: { credential: "a".repeat(64), rp_id: "new.example.test", origin: "https://new.example.test" },
  };
  render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(screen.getByRole("region", { name: "New owner key" })).toBeVisible();
  expect(screen.getByRole("region", { name: "New owner key" })).toHaveTextContent("new.example.test");
  expect(screen.getByRole("region", { name: "New owner key" })).toHaveTextContent("https://new.example.test");
});

it("shows all widening fields and unknown fields above Approve with disclosures closed", async () => {
  const diff = {
    egress: ["api.example:443"],
    egress_expires_utc: 1800000000,
    ports: [8080],
    credential_types: ["github-read"],
    mcp: ["docs"],
    skills: ["review"],
    runtime: {
      vcpu: 4,
      memory_gib: 8,
      disk_gib: 40,
      bridge: "bot",
      ingress_ports: [8080],
      guest_docker_override: true,
      reserved_address: "10.231.0.2",
    },
    bot: {
      revision: 1,
      manifest_sha256: "a".repeat(64),
      configuration: {
        guest_hostname: "bot.example.com",
        agents: [{ id: "helper", role: "assistant", delegates: [] }],
      },
      configuration_sha256: "c".repeat(64),
    },
    provisioning: {
      instance: "bot-shop",
      template: "workspace",
      fingerprint: "d".repeat(64),
      current: null,
      connector: "10.231.0.1",
    },
    future_field: { scope: "new" },
    recipe: "web-tools",
    recipe_digest: "a".repeat(64),
    workspace: "shop",
    absent: null,
    empty: [],
    blank: "",
    previous: "b".repeat(64),
  };
  const operation = { ...op, kind: "change-set", parameters: { canonical_diff: JSON.stringify(diff) } };
  const { container } = render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  const approve = screen.getByRole("button", { name: "Approve with passkey" });
  expect(container.querySelector("details")).not.toHaveAttribute("open");
  for (const label of [
    "Allows outgoing traffic to api.example:443 until",
    "Existing shorter grants are kept",
    "Opens port 8080",
    "Grants the github-read credential",
    "Enables MCP server docs",
    "Installs skill review",
    "vCPU: 4",
    "Memory (GiB): 8",
    "Disk (GiB): 40",
    "Network bridge: Bot network",
    "Ingress ports: 8080",
    "Guest Docker override: Enabled",
    "Reserved address: 10.231.0.2",
    "Configures bot (revision: 1, manifest_sha256:",
    "Provisions workspace (instance: bot-shop, template: workspace",
    'future_field: {"scope":"new"}',
    "Installs recipe web-tools (pinned version)",
    "In workspace shop",
  ]) {
    const row = Array.from(container.querySelectorAll(".parameter-summary li")).find((row) =>
      row.textContent?.includes(label),
    )!;
    expect(row).toBeVisible();
    expect(row.compareDocumentPosition(approve) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  }
  const summary = container.querySelector(".change-summary")!;
  for (const key of ["absent", "empty", "blank", "previous", "recipe_digest"])
    expect(summary).not.toHaveTextContent(key);
  expect(summary.compareDocumentPosition(approve) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  fireEvent.click(screen.getByText("Technical details"));
  const signed = screen.getByRole("region", { name: "Signed operation" });
  for (const field of signed.querySelectorAll("dt, dd")) expect(field).toBeVisible();
});

it.each([
  ["clear-pause", "task-one", {}, "Clears the pause for task-one"],
  ["restore", "shop", { snapshot: "backup-1" }, "Restores workspace shop’s local disk"],
  [
    "egress",
    "shop",
    { host: "api.example.com", port: "443", expiry: "1800000000" },
    "Allows outgoing traffic to api.example.com:443 until",
  ],
] as const)("summarizes %s in the default view", async (kind, target, parameters, expected) => {
  const operation = { ...op, kind, target, parameters: parameters as Record<string, string> };
  const { container } = render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(container.querySelector("details")).not.toHaveAttribute("open");
  const summary = container.querySelector(".change-summary")!;
  expect(summary).toHaveTextContent(expected);
  expect(summary).toBeVisible();
});
it("only hides integrity fields in canonical change sets and thaw epoch", async () => {
  const parameters = {
    id: "future-id",
    digest: "future-digest",
    previous: "prior",
    recipe_digest: "recipe",
    epoch: "future-epoch",
  };
  const operation = { ...op, kind: "future-action", parameters };
  const { container } = render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  for (const [key, value] of Object.entries(parameters))
    expect(container.querySelector(".change-summary")).toHaveTextContent(`${key}: ${value}`);
});

it("flags an unusual thaw target in the default view", async () => {
  const operation = { ...op, kind: "thaw", target: "everything", parameters: { epoch: "ab".repeat(32) } };
  const { container } = render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(container.querySelector(".change-summary")).toHaveTextContent("Unusual target: everything");
});

it("shows each signed batch member by mapped name with ID fallback and all signed fields before approval", async () => {
  const operation = {
    ...op,
    kind: "os-update",
    node: "batch",
    target: "fleet",
    parameters: {
      nodes: JSON.stringify(["node-a", "node-b"]),
      version: "v2",
      image_digest: `sha256:${"a".repeat(64)}`,
      manifest_digest: "b".repeat(64),
    },
  };
  const value = { operation, digest: hex(await operationDigest(operation)) };
  const { container } = render(
    <ApprovalScreen
      pending={value}
      credentialId="AQ"
      submit={vi.fn()}
      machineNames={(id) => (id === "node-a" ? "Carrot" : id)}
    />,
  );
  const selection = screen.getByRole("region", { name: "OS update selection" });
  expect(selection).toHaveTextContent("Carrot");
  expect(selection).toHaveTextContent("node-a");
  expect(selection).toHaveTextContent("node-b");
  expect(selection).not.toHaveTextContent("This machine");
  expect(screen.getByText("2 selected machines")).toBeVisible();
  expect(container.querySelector("details")).toHaveAttribute("open");
  expect(await screen.findByText(value.digest)).toBeVisible();
});

it("flags unusual OS update node and target", async () => {
  const operation = {
    ...op,
    kind: "os-update",
    node: "unexpected-node",
    target: "unexpected-target",
    parameters: { nodes: JSON.stringify(["node-a"]) },
  };
  const { container } = render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(container.querySelector(".deletion-warning")).toHaveTextContent(
    "Unusual OS update node or target: unexpected-node / unexpected-target",
  );
});

it("handles transport loss after dispatch as Result unconfirmed and forbids re-signing", async () => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "pinned",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AA", authenticatorData: "AA", signature: "AA", userHandle: null },
  });
  const submit = vi.fn().mockRejectedValue(new Error("Network timeout after dispatch"));
  const value = await pending();
  const onDismiss = vi.fn();
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={submit} onDismiss={onDismiss} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(submit).toHaveBeenCalledOnce());
  expect(await screen.findByRole("alert")).toHaveTextContent("Result unconfirmed");
  expect(screen.getByText(/The machine may have acted/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Open Machines" })).toBeVisible();
  fireEvent.click(screen.getByText("Technical diagnostics"));
  expect(screen.getByText(/Network timeout after dispatch/)).toBeVisible();
  // No repeat signing button offered
  expect(screen.queryByRole("button", { name: /Approve with passkey/ })).toBeNull();
  // Dismiss is available
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  await waitFor(() => expect(onDismiss).toHaveBeenCalledOnce());
});

it.each([
  ["remove-machine", 409, "Nothing changed."],
  ["return-machine", 409, "Nothing changed."],
  ["remove-machine", 504, "Result unconfirmed"],
  ["restore", 409, "Result unconfirmed"],
])("shows the hub's own refusal of %s with status %i", async (kind, status, shown) => {
  const { ApiError } = await import("@/lib/api");
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "pinned",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AA", authenticatorData: "AA", signature: "AA", userHandle: null },
  });
  const operation = { ...(await pending()).operation, kind, target: "fleet", parameters: {} };
  const value = { operation, digest: hex(await operationDigest(operation)) };
  const submit = vi.fn().mockRejectedValue(new ApiError(status, "Nothing changed."));
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={submit} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(shown);
});

it("permits retry when signing is cancelled BEFORE dispatch without claiming outcome unknown", async () => {
  const passkey = await import("@/lib/passkey");
  const sign = vi
    .spyOn(passkey, "signOperation")
    .mockRejectedValueOnce(new Error("User cancelled passkey dialog"));
  const submit = vi.fn();
  const value = await pending();
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={submit} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(sign).toHaveBeenCalledOnce());
  expect(submit).not.toHaveBeenCalled();
  expect(screen.getByRole("alert")).toHaveTextContent("User cancelled passkey dialog");
  expect(screen.queryByRole("heading", { name: "Result unconfirmed" })).toBeNull();
  // Re-sign button remains available
  expect(screen.getByRole("button", { name: "Approve with passkey" })).toBeEnabled();
});

it("persists outcome unknown advisory across remount/reload and reconciles explicitly", async () => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "pinned",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AA", authenticatorData: "AA", signature: "AA", userHandle: null },
  });
  const submit = vi.fn().mockRejectedValue(new Error("Response connection reset by peer"));
  const value = await pending();
  const { unmount } = render(<ApprovalScreen pending={value} credentialId="AQ" submit={submit} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Result unconfirmed");
  const verifyLink = screen.getByRole("link", { name: "Open Machines" });
  expect(verifyLink).toBeVisible();

  // Simulate navigating away / remounting with the same surviving queued request
  unmount();
  const freshSubmit = vi.fn();
  const second = render(<ApprovalScreen pending={value} credentialId="AQ" submit={freshSubmit} />);

  // Should immediately mount in Result unconfirmed state; signing button is suppressed
  expect(screen.getByRole("alert")).toHaveTextContent("Result unconfirmed");
  expect(screen.queryByRole("button", { name: /Approve with passkey/ })).toBeNull();
  expect(JSON.stringify(window.localStorage)).not.toContain("Response connection reset by peer");

  const id = hex(Uint8Array.from(value.operation.id));
  const key = `veg-unknown-outcome:${id}:${value.digest}:${value.operation.node}`;
  localStorage.setItem(
    key,
    JSON.stringify({ ...JSON.parse(localStorage.getItem(key) ?? "{}"), acknowledgedAt: 2 }),
  );
  second.unmount();
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={freshSubmit} />);
  expect(screen.getByText("You marked this as checked. The result is still unconfirmed.")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  expect(freshSubmit).not.toHaveBeenCalled();
});

it("saves the advisory before dispatch so reload during an in-flight request cannot invite re-signing", async () => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "pinned",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AA", authenticatorData: "AA", signature: "AA", userHandle: null },
  });
  const submit = vi.fn(() => new Promise(() => {}));
  const value = await pending();
  const { unmount } = render(<ApprovalScreen pending={value} credentialId="AQ" submit={submit} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(submit).toHaveBeenCalledOnce());
  unmount();
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={vi.fn()} />);
  expect(screen.getByRole("alert")).toHaveTextContent("Result unconfirmed");
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  const entries = Object.keys(localStorage).filter((key) => key.startsWith("veg-unknown-outcome:"));
  expect(entries).toHaveLength(1);
  expect(Object.keys(JSON.parse(localStorage.getItem(entries[0] ?? "") ?? "{}"))).toEqual([
    "opId",
    "digest",
    "destination",
    "recordedAt",
  ]);
});

it("does not poison unrelated or new operations when an operation has an unknown outcome", async () => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "pinned",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AA", authenticatorData: "AA", signature: "AA", userHandle: null },
  });
  const submitFail = vi.fn().mockRejectedValue(new Error("Timeout"));
  const op1 = await pending();
  const { unmount } = render(<ApprovalScreen pending={op1} credentialId="AQ" submit={submitFail} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Result unconfirmed");
  unmount();

  // Now render an unrelated/new operation
  const op2Raw = { ...op, id: Array(32).fill(2) };
  const op2 = { operation: op2Raw, digest: hex(await operationDigest(op2Raw)) };
  render(<ApprovalScreen pending={op2} credentialId="AQ" submit={vi.fn()} />);

  // op2 must NOT be poisoned by op1's advisory
  expect(screen.queryByRole("heading", { name: "Result unconfirmed" })).toBeNull();
  expect(screen.getByRole("button", { name: "Approve with passkey" })).toBeEnabled();
});

it("reports storage unavailability truthfully without claiming false persistence guarantee", async () => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "pinned",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AA", authenticatorData: "AA", signature: "AA", userHandle: null },
  });
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new Error("QuotaExceededError or security policy forbids storage");
  });
  const submit = vi.fn().mockRejectedValue(new Error("Lost connection"));
  const value = await pending();
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={submit} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Result unconfirmed");
  expect(
    screen.getByText(/Storage unavailable: this warning cannot be saved across browser reloads/),
  ).toBeVisible();
});

it("handles corrupt storage safely by suppressing re-signing until verified", async () => {
  const value = await pending();
  const opIdHex = value.operation.id.map((b) => b.toString(16).padStart(2, "0")).join("");
  window.localStorage.setItem(
    `veg-unknown-outcome:${opIdHex}:${value.digest}:${value.operation.node}`,
    "corrupt-json{",
  );
  render(<ApprovalScreen pending={value} credentialId="AQ" submit={vi.fn()} />);
  expect(screen.getByRole("alert")).toHaveTextContent("Result unconfirmed");
  expect(screen.getByText(/saved result could not be read/)).toBeVisible();
  expect(screen.queryByRole("button", { name: /Approve with passkey/ })).toBeNull();
});

it.each(["workspace-create", "model-route", "model-route-create"])(
  "explains %s in plain language with exact technical details",
  async (kind) => {
    const workspace = JSON.stringify({
      name: "shop",
      size_gib: 64,
      vcpu: 4,
      memory_gib: 8,
      template: "ubuntu-26.04-v1",
    });
    const operation = {
      ...op,
      kind: kind === "model-route-create" ? "model-route" : kind,
      target: kind === "workspace-create" ? "shop" : "node",
      parameters:
        kind === "workspace-create"
          ? { workspace, extra_signed_parameter: "Inspect this value too" }
          : {
              broker_config:
                '{"route":"subscription","task_limit":{"tokens":1000000,"requests":100},"day_limit":{"tokens":10000000,"requests":1000},"models":["gpt-6.1-sol","claude-sonnet-4-5-20250929"],"catalog_providers":["claude"],"max_input_tokens":131072,"max_output_tokens":131072}',
              previous_digest: "a".repeat(64),
              ...(kind === "model-route-create" ? { previous_state: "absent" } : {}),
            },
    };
    const value = { operation, digest: hex(await operationDigest(operation)) };
    render(<ApprovalScreen pending={value} credentialId="AQ" submit={vi.fn()} machineDisplayName="Carrot" />);
    expect(
      screen.getByRole("heading", {
        name: kind === "workspace-create" ? "Create workspace shop" : "Connect models on Carrot",
      }),
    ).toBeVisible();
    if (kind === "workspace-create") {
      expect(
        screen.getByText(
          "Create workspace shop: 64 GiB disk, 4 CPU cores, 8 GiB memory, 15 GiB root disk, system version ubuntu-26.04-v1. T3 Connect: on",
        ),
      ).toBeVisible();
      expect(screen.getAllByText("shop")[0]).toBeVisible();
      expect(screen.getByText(/Creating this workspace approves/)).toHaveTextContent(
        "Opens clerk.t3.codes, relay.t3.codes, github.com, release-assets.githubusercontent.com and objects.githubusercontent.com on HTTPS 443 while T3 Connect is enabled; for one hour also opens api.github.com, registry.npmjs.org and t3.codes.",
      );
    } else {
      expect(screen.getByText(/Turn on models for agents/)).toBeVisible();
      expect(screen.getByText(/All models offered/)).toHaveTextContent("available automatically");
      expect(screen.getByText(/All models offered/)).toHaveTextContent(
        "No per-model approval or broker request limits",
      );
    }
    const details = screen.getByText("Technical details").closest("details");
    if (kind === "workspace-create") {
      expect(details?.textContent).toContain("Parameter: workspace.size_gib");
      expect(details?.textContent).toContain(workspace);
      expect(details?.textContent).toContain("Parameter: extra_signed_parameter");
      expect(details?.textContent).toContain("Inspect this value too");
    } else if ("broker_config" in operation.parameters)
      expect(details?.textContent).toContain(operation.parameters.broker_config);
  },
);

it.each([
  ["{", "Invalid broker configuration"],
  ["null", "Invalid broker configuration"],
  ['{"route":"metered"}', "Invalid broker configuration"],
  ["{}", "Invalid broker configuration"],
])("refuses invalid broker config %s before signing", async (broker_config, message) => {
  const operation = { ...op, kind: "model-route", parameters: { broker_config } };
  render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(screen.getByRole("alert")).toHaveTextContent(message);
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
});

it("keeps legacy configuration visible in technical details without enforcing its limits", async () => {
  const broker_config =
    '{"route":"subscription","task_limit":{"tokens":18446744073709551615,"requests":9007199254740993},"day_limit":{"tokens":18446744073709551614,"requests":9007199254740995},"models":["gpt-6.1-sol"],"max_input_tokens":9007199254740997,"max_output_tokens":9007199254740999}';
  const operation = { ...op, kind: "model-route", parameters: { broker_config } };
  render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(screen.queryByText(/Per request:/)).toBeNull();
  expect(screen.getByRole("button", { name: "Approve with passkey" })).toBeVisible();
  expect(screen.getByText("Technical details").closest("details")?.textContent).toContain(broker_config);
});

it.each([true, false])("explains T3 Connect approval before signing (%s)", async (enabled) => {
  const operation = { ...op, kind: "t3-connect", target: "demo", parameters: { enabled: String(enabled) } };
  render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(
    screen.getByText(new RegExp(`${enabled ? "Enable" : "Disable"} T3 Connect for demo`)),
  ).toHaveTextContent("Approval stops the workspace; start it again");
  if (enabled) {
    for (const text of [
      "clerk.t3.codes",
      "relay.t3.codes",
      "github.com",
      "release-assets.githubusercontent.com",
      "objects.githubusercontent.com",
      "api.github.com",
      "registry.npmjs.org",
      "t3.codes",
      "198.41.192.0/24",
      "198.41.200.0/24",
      "10.231.0.1:5354",
    ])
      expect(screen.getByText(/Opens clerk/)).toHaveTextContent(text);
    expect(screen.getByText(/Opens clerk/)).toHaveTextContent(
      "Opens clerk.t3.codes, relay.t3.codes, github.com, release-assets.githubusercontent.com and objects.githubusercontent.com on HTTPS 443 while T3 Connect is enabled; for one hour also opens api.github.com, registry.npmjs.org and t3.codes.",
    );
    expect(screen.getByText(/Any process in this workspace/)).toBeVisible();
  } else expect(screen.getByText(/This removes the T3 Connect network exceptions/)).toBeVisible();
});
it("explains irreversible workspace deletion and the local disk boundary", async () => {
  const operation = {
    ...op,
    kind: "workspace-delete",
    target: "demo",
    parameters: { size: "64GiB", created_at: "2026-01-01T00:00:00Z" },
  };
  render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
      machineDisplayName="Carrot"
    />,
  );
  expect(
    screen.getByText(
      "Permanently deletes workspace demo on Carrot: its VM, its /workspace disk and all its snapshots. This cannot be undone; snapshots and restore cannot bring it back. Pushed code, sent messages and spend are not affected.",
    ),
  ).toBeVisible();
  expect(screen.getByText(/Permanently deletes workspace/)).toHaveClass("deletion-warning");
  expect(screen.queryByText("workspace-delete: demo")).not.toBeInTheDocument();
  expect(
    screen.getByText(
      new RegExp(`Size: 64GiB · Created: ${new Date("2026-01-01T00:00:00Z").toLocaleString()}`),
    ),
  ).toBeVisible();
  expect(screen.getByText("2026-01-01T00:00:00Z")).toBeInTheDocument();
});

it("shows the exact local-disk scope wording on a restore approval", async () => {
  const operation = { ...op, kind: "restore", target: "demo", parameters: { snapshot: "clean-1" } };
  render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  // Said once, in the sentence that names the workspace.
  expect(
    screen.getByText("Restores workspace demo’s local disk. It cannot undo pushes, messages or spend."),
  ).toBeVisible();
  expect(screen.getByText("From checkpoint clean-1")).toBeVisible();
});

it("shows whole-machine sizes and fixed creation mode in approval", async () => {
  const operation = {
    ...op,
    kind: "workspace-create",
    target: "demo",
    parameters: {
      workspace: JSON.stringify({
        name: "demo",
        template: "ubuntu-26.04-3.5.0",
        size_gib: 350,
        vcpu: 14,
        memory_gib: 25,
        t3_connect: false,
        whole_machine: true,
      }),
    },
  };
  render(
    <ApprovalScreen
      pending={{ operation, digest: hex(await operationDigest(operation)) }}
      credentialId="AQ"
      submit={vi.fn()}
    />,
  );
  expect(screen.queryByText(/Opens clerk/)).not.toBeInTheDocument();
  expect(screen.getByText(/350 GiB disk, 14 CPU cores, 25 GiB memory, 15 GiB root disk/)).toHaveTextContent(
    "whole machine, fixed sizes",
  );
});
