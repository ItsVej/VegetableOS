import { sha256 } from "@noble/hashes/sha2.js";
export type ReleaseKey = { label: string; public_key: string };
// Matches veg_common::release::MAX_ISO_SIZE: below 8 GiB (decisions 63 and 80).
export const MAX_ISO_SIZE = 8 * 1024 ** 3 - 1;
export class ReleaseVerificationError extends Error {
  constructor(
    public field: "manifest" | "signature" | "iso",
    message: string,
  ) {
    super(message);
  }
}

/** A release holds the ISO in parts, `vegetableos-live.iso.part0` and up. The checksum covers them joined. */
export function joinIso(files: FormDataEntryValue[]): File | undefined {
  const parts = files.filter((f): f is File => f instanceof File && f.size > 0);
  parts.sort((a, b) => a.name.localeCompare(b.name));
  return parts.length > 1 ? new File(parts, "vegetableos-live.iso") : parts[0];
}

const hex = (v: Uint8Array) => Array.from(v, (b) => b.toString(16).padStart(2, "0")).join("");
function unhex(value: string): Uint8Array<ArrayBuffer> {
  if (!/^(?:[0-9a-f]{2})+$/.test(value))
    throw new ReleaseVerificationError("signature", "Release signature refused");
  return Uint8Array.from(value.match(/../g) ?? [], (v) => Number.parseInt(v, 16));
}
function exact(value: unknown, fields: string[]): asserts value is Record<string, unknown> {
  if (
    !value ||
    typeof value !== "object" ||
    Array.isArray(value) ||
    Object.keys(value).join() !== fields.join()
  )
    throw new ReleaseVerificationError("manifest", "Invalid release manifest");
}
/** Authenticate small metadata first, then hash the ISO in bounded 1 MiB reads. No writes. */
export async function verifyRelease(
  keys: ReleaseKey[],
  iso: Blob,
  manifest: Blob,
  signature: Blob,
): Promise<string> {
  if (!keys.length) throw new ReleaseVerificationError("signature", "No release key pinned yet");
  if (manifest.size > 16384) throw new ReleaseVerificationError("manifest", "Invalid release manifest");
  if (signature.size !== 128) throw new ReleaseVerificationError("signature", "Release signature refused");
  try {
    return await verifyMetadata(keys, iso, manifest, signature);
  } catch (error) {
    if (error instanceof ReleaseVerificationError) throw error;
    throw new ReleaseVerificationError("manifest", "Invalid release manifest");
  }
}
async function verifyMetadata(
  keys: ReleaseKey[],
  iso: Blob,
  manifest: Blob,
  signature: Blob,
): Promise<string> {
  const bytes = new Uint8Array(await manifest.arrayBuffer());
  const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  const m: unknown = JSON.parse(text);
  const format = m && typeof m === "object" && "format" in m ? m.format : null;
  const hasCli = format === 2 || (format === 3 && m && typeof m === "object" && "cli" in m);
  exact(m, [
    "format",
    "tag",
    "commit",
    "iso",
    "image",
    "created",
    ...(hasCli ? ["cli"] : []),
    ...(format === 3 ? ["workspace_template"] : []),
  ]);
  if (format === 3) {
    exact(m.workspace_template, ["version", "digest"]);
    const template = m.workspace_template;
    if (
      typeof template.version !== "string" ||
      !/^ubuntu-26[.]04-(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)$/.test(template.version) ||
      template.version
        .slice("ubuntu-26.04-".length)
        .split(".")
        .some((v) => BigInt(v) > 18446744073709551615n) ||
      typeof template.digest !== "string" ||
      !/^sha256:[a-f0-9]{64}$/.test(template.digest)
    )
      throw new ReleaseVerificationError("manifest", "Invalid release manifest");
  }
  if (hasCli) {
    if (!Array.isArray(m.cli) || !m.cli.length || m.cli.length > 6)
      throw new ReleaseVerificationError("manifest", "Invalid release manifest");
    let previous = "";
    for (const item of m.cli) {
      exact(item, ["platform", "size", "sha256", "url"]);
      if (
        typeof item.platform !== "string" ||
        !/^(x86_64|aarch64)-(unknown-linux-(gnu|musl)|apple-darwin)$/.test(item.platform) ||
        item.platform <= previous ||
        !Number.isSafeInteger(item.size) ||
        Number(item.size) <= 0 ||
        Number(item.size) > 268435456 ||
        typeof item.sha256 !== "string" ||
        !/^[a-f0-9]{64}$/.test(item.sha256) ||
        item.url !== `https://github.com/ItsVej/VegetableOS/releases/download/${m.tag}/veg-${item.platform}`
      )
        throw new ReleaseVerificationError("manifest", "Invalid release manifest");
      previous = item.platform;
    }
  }
  exact(m.iso, ["name", "size", "sha256", "url"]);
  exact(m.image, ["ref", "digest"]);
  if (
    (m.format !== 1 && m.format !== 2 && m.format !== 3) ||
    typeof m.tag !== "string" ||
    !/^v[a-zA-Z0-9._-]*$/.test(m.tag) ||
    m.tag.length > 128 ||
    typeof m.commit !== "string" ||
    !/^[a-f0-9]{40}$/.test(m.commit) ||
    m.iso.name !== "vegetableos-live.iso" ||
    !Number.isSafeInteger(m.iso.size) ||
    Number(m.iso.size) <= 0 ||
    Number(m.iso.size) > MAX_ISO_SIZE ||
    typeof m.iso.sha256 !== "string" ||
    !/^[a-f0-9]{64}$/.test(m.iso.sha256) ||
    m.iso.url !== `https://github.com/ItsVej/VegetableOS/releases/download/${m.tag}/vegetableos-live.iso` ||
    m.image.ref !== `ghcr.io/itsvej/vegetableos:${m.tag}` ||
    typeof m.image.digest !== "string" ||
    !/^sha256:[a-f0-9]{64}$/.test(m.image.digest) ||
    typeof m.created !== "string" ||
    !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(m.created) ||
    !Number.isFinite(Date.parse(m.created)) ||
    new Date(m.created).toISOString() !== m.created.replace("Z", ".000Z")
  )
    throw new ReleaseVerificationError("manifest", "Invalid release manifest");
  if (JSON.stringify(m) !== text) throw new ReleaseVerificationError("manifest", "Noncanonical manifest");
  const sig = unhex(await signature.text());
  let verified = false;
  for (const key of keys) {
    const imported = await crypto.subtle.importKey("raw", unhex(key.public_key), "Ed25519", false, [
      "verify",
    ]);
    if (await crypto.subtle.verify("Ed25519", imported, sig, bytes)) {
      verified = true;
      break;
    }
  }
  if (!verified) throw new ReleaseVerificationError("signature", "Release signature refused");
  if (iso.size !== m.iso.size) throw new ReleaseVerificationError("iso", "ISO checksum mismatch");
  const hash = sha256.create();
  for (let offset = 0; offset < iso.size; offset += 1024 * 1024)
    hash.update(new Uint8Array(await iso.slice(offset, offset + 1024 * 1024).arrayBuffer()));
  if (hex(hash.digest()) !== m.iso.sha256) throw new ReleaseVerificationError("iso", "ISO checksum mismatch");
  return m.tag;
}
