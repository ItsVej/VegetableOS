import { webcrypto } from "node:crypto";
import { readFileSync } from "node:fs";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import axe from "axe-core";
import type { Pending } from "@/lib/api";
import { hex, operationDigest, verifiedChallenge } from "@/lib/approval";
import { ApprovalScreen } from "./approval";
import { Panic } from "./panic";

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
});
it("renders canonical fields and hostile strings inert", async () => {
  const value = await pending();
  const { container } = render(<ApprovalScreen pending={value} credentialId="AQ" submit={vi.fn()} />);
  expect(screen.getByText("node-a")).toBeVisible();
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
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  expect((await screen.findAllByRole("alert"))[0]).toHaveTextContent("Digest mismatch");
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
  const trigger = screen.getByRole("button", { name: "Frost entire garden" });
  fireEvent.click(trigger);
  expect(run).not.toHaveBeenCalled();
  expect(screen.getByRole("alertdialog")).toHaveTextContent("no automatic rollback");
  await waitFor(() => expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus());
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(trigger).toHaveFocus());
  fireEvent.click(trigger);
  fireEvent.click(screen.getByRole("button", { name: "Confirm frost" }));
  await waitFor(() => expect(run).toHaveBeenCalledOnce());
  expect(await screen.findByRole("status")).toHaveTextContent("contained");
  expect(screen.getByRole("status")).toHaveFocus();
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
  expect(screen.getByText(String.raw`repo\u{202E}txt\u{200B}`)).toBeVisible();
  expect(screen.getByText(String.raw`a\u{FEFF}b\u{0001}\u{2028}\u{2065}`)).toBeVisible();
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
  expect(screen.getByText(`a${escaped}b`)).toBeVisible();
  expect(screen.getByRole("note")).toHaveTextContent("Warning");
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
  for (const text of ["thaw", "node-", "repo-"]) expect(screen.getByText(`${text}\\u{00E9}`)).toBeVisible();
  expect(screen.getByText("Parameter: key\\u{00E9}")).toBeVisible();
  expect(screen.getByText("café")).toBeVisible();
  expect(screen.getByRole("note")).toBeVisible();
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
    expect(expiry).toHaveTextContent("0.0 minutes remaining");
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
  expect(container.querySelector("pre")?.textContent).toBe(diff);
  expect(container.textContent).toContain(new Date(1800000000 * 1000).toLocaleString());
  expect(container.textContent).toContain("Existing shorter expiries are retained");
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
  expect(screen.getByRole("region", { name: "New owner key" })).toHaveTextContent("new.example.test");
  expect(screen.getByRole("region", { name: "New owner key" })).toHaveTextContent("https://new.example.test");
});
