import { File as NodeFile } from "node:buffer";
import { webcrypto } from "node:crypto";
import { readFileSync } from "node:fs";
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import keys from "../../../fixtures/releases/keys.json";
import pinnedKeys from "../../../releases/keys.json";
import { App } from "./app";
import { joinIso, MAX_ISO_SIZE, verifyRelease } from "./release";

const media = vi.hoisted(() => ({
  locate: vi.fn().mockResolvedValue({}),
  personalize: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("@vegetableos/install-config/media", () => media);
const fixture = (name: string) =>
  new NodeFile([readFileSync(`../../fixtures/releases/${name}`)], name) as unknown as File;
// Node's File supplies real Blob reads; jsdom's File does not implement arrayBuffer.
const config = `version = 1
[machine]
hostname = "veg-test"
role = "hub"
[owner]
ssh_keys = ["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"]
[install]
target = "blank"
`;
it.each([
  ["good", "", ""],
  ["bad-signature", "Release signature refused", "signature"],
  ["wrong-key", "Release signature refused", "signature"],
  ["swapped", "ISO checksum mismatch", "iso"],
  ["unknown-key", "Invalid release manifest", "manifest"],
  ["wrong-format", "Invalid release manifest", "manifest"],
  ["bom", "Invalid release manifest", "manifest"],
  ["noncanonical", "Noncanonical manifest", "manifest"],
  ["signature-newline", "Release signature refused", "signature"],
  ["signature-uppercase", "Release signature refused", "signature"],
])("UI refuses writes until release vector %s is verified", async (name, message, field) => {
  media.locate.mockClear();
  vi.stubGlobal("crypto", webcrypto);
  const { container } = render(<App releaseKeys={keys} />);
  const iso = fixture(name === "swapped" ? "swapped.iso" : "good.iso");
  const vector = name === "swapped" ? "good" : name;
  const manifest = fixture(`${vector}.json`),
    sig = fixture(`${vector}.sig`);
  if (name === "good") expect(await verifyRelease(keys, iso, manifest, sig)).toBe("v0.0.0-test");
  else await expect(verifyRelease(keys, iso, manifest, sig)).rejects.toThrow(message);
  const imported = new NodeFile([config], "vegos.toml") as unknown as File;
  const files: Record<string, File> = { iso, manifest, signature: sig, config: imported };
  const originalFile = globalThis.File;
  vi.stubGlobal("File", NodeFile);
  const data = vi.spyOn(globalThis, "FormData").mockImplementation(
    class {
      get(name: string) {
        return files[name];
      }
      getAll(name: string) {
        return [this.get(name)];
      }
    } as unknown as typeof FormData,
  );
  fireEvent.click(screen.getByRole("button", { name: "Verify release files" }));
  if (name === "good") {
    await screen.findByText(/verified \(/);
    fireEvent.click(screen.getByLabelText(/I understand the stick/));
    fireEvent.submit(container.querySelector("form") as HTMLFormElement);
    fireEvent.click(await screen.findByRole("button", { name: "Save validated personal ISO locally" }));
    await screen.findByText("Personal ISO saved and verified. Config cleared.");
    expect(media.personalize).toHaveBeenCalledOnce();
  } else {
    await screen.findByText(message, { selector: `#${field}-error` });
    expect(media.locate).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "Save validated personal ISO locally" }),
    ).not.toBeInTheDocument();
    expect(media.personalize).not.toHaveBeenCalled();
  }
  data.mockRestore();
  vi.stubGlobal("File", originalFile);
  media.personalize.mockClear();
});

it("production pins the owner keys and refuses test-signed releases", async () => {
  render(<App />);
  expect(screen.queryByText(/No release key pinned yet\. Verification is unavailable/)).toBeNull();
  expect(screen.queryByText(/pinned yet/)).toBeNull();
  expect(pinnedKeys).toEqual([
    {
      label: "owner release key 2026-11",
      public_key: "b0afb1686c19ef502f045b788675707c23c81ac409e0a1a3d69d0c73dc183e4c",
    },
    {
      label: "owner release key 2026-11-08",
      public_key: "8549ca30d7745d2d2ab8f877b6090b79fc86f3fb89905b0519ce702d99fb5ea2",
    },
  ]);
  expect(pinnedKeys.some((p) => keys.some((t) => t.public_key === p.public_key))).toBe(false);
  await expect(
    verifyRelease([], fixture("good.iso"), fixture("good.json"), fixture("good.sig")),
  ).rejects.toThrow("No release key pinned yet");
  await expect(
    verifyRelease(pinnedKeys, fixture("good.iso"), fixture("good.json"), fixture("good.sig")),
  ).rejects.toThrow("Release signature refused");
});
it.each([
  "2026-11-02t00:00:00z",
  "2026-11-02T00:00:60Z",
  "2026-06-30T23:59:60Z",
  "2026-02-30T00:00:00Z",
  "2026-11-02T24:00:00Z",
])("refuses created %s", async (created) => {
  const m = JSON.parse(await fixture("good.json").text());
  m.created = created;
  await expect(
    verifyRelease(
      keys,
      fixture("good.iso"),
      new NodeFile([JSON.stringify(m)], "manifest.json") as unknown as File,
      fixture("good.sig"),
    ),
  ).rejects.toThrow("Invalid release manifest");
});

it.each([
  [2_541_252_608, "Release signature refused"],
  [MAX_ISO_SIZE, "Release signature refused"],
  [MAX_ISO_SIZE + 1, "Invalid release manifest"],
])("accepts ISO size %i up to the 8 GiB cap", async (size, error) => {
  // A size the format accepts reaches the signature check; one over the cap is refused first.
  const m = JSON.parse(await fixture("good.json").text());
  m.iso.size = size;
  await expect(
    verifyRelease(
      keys,
      fixture("good.iso"),
      new NodeFile([JSON.stringify(m)], "manifest.json") as unknown as File,
      fixture("good.sig"),
    ),
  ).rejects.toThrow(error);
});

it.each([2, 3])("verifies format %i metadata and refuses a swapped digest", async (format) => {
  vi.stubGlobal("crypto", webcrypto);
  const manifest = JSON.parse(readFileSync("../../fixtures/releases/good.json", "utf8"));
  manifest.format = format;
  manifest.cli = [
    {
      platform: "x86_64-unknown-linux-gnu",
      size: 3,
      sha256: "a".repeat(64),
      url: `https://github.com/ItsVej/VegetableOS/releases/download/${manifest.tag}/veg-x86_64-unknown-linux-gnu`,
    },
  ];
  if (format === 3)
    manifest.workspace_template = { version: "ubuntu-26.04-3.2.0", digest: `sha256:${"a".repeat(64)}` };
  const pair = (await webcrypto.subtle.generateKey("Ed25519", true, [
    "sign",
    "verify",
  ])) as import("node:crypto").webcrypto.CryptoKeyPair;
  const publicKey = Buffer.from(await webcrypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
  const bytes = new TextEncoder().encode(JSON.stringify(manifest));
  const sig = Buffer.from(await webcrypto.subtle.sign("Ed25519", pair.privateKey, bytes)).toString("hex");
  const iso = fixture("good.iso");
  const blob = (value: string) => new NodeFile([value], "input") as unknown as Blob;
  expect(
    await verifyRelease(
      [{ label: "ephemeral test", public_key: publicKey }],
      iso,
      blob(JSON.stringify(manifest)),
      blob(sig),
    ),
  ).toBe(manifest.tag);
  if (format === 3) manifest.workspace_template.digest = `sha256:${"b".repeat(64)}`;
  else manifest.cli[0].sha256 = "b".repeat(64);
  await expect(
    verifyRelease(
      [{ label: "ephemeral test", public_key: publicKey }],
      iso,
      blob(JSON.stringify(manifest)),
      blob(sig),
    ),
  ).rejects.toThrow("Release signature refused");
});

it("joins the parts of a release before it checks them", async () => {
  vi.stubGlobal("crypto", webcrypto);
  vi.stubGlobal("File", NodeFile);
  const bytes = readFileSync("../../fixtures/releases/good.iso");
  const part = (index: number, from: number, to?: number) =>
    new NodeFile([bytes.subarray(from, to)], `vegetableos-live.iso.part${index}`) as unknown as File;
  const parts = [part(2, 20), part(0, 0, 10), part(1, 10, 20)];
  const check = (iso?: File) => verifyRelease(keys, iso as File, fixture("good.json"), fixture("good.sig"));
  expect(await check(joinIso(parts))).toBe("v0.0.0-test");
  await expect(check(joinIso(parts.slice(1)))).rejects.toThrow("ISO checksum mismatch");
  expect(joinIso([])).toBeUndefined();
});
