import type { Operation, Pending } from "./api";

const encoder = new TextEncoder();
export function validateOperation(value: unknown): asserts value is Operation {
  if (!value || typeof value !== "object") throw new Error("Missing canonical operation");
  const op = value as Operation;
  if (
    Object.keys(op).sort().join(",") !== "expires,id,kind,node,parameters,target" ||
    ![op.kind, op.node, op.target].every((x) => typeof x === "string" && x.length > 0) ||
    !Number.isSafeInteger(op.expires) ||
    op.expires < 0 ||
    !Array.isArray(op.id) ||
    op.id.length !== 32 ||
    !op.id.every((x) => Number.isInteger(x) && x >= 0 && x <= 255) ||
    !op.parameters ||
    typeof op.parameters !== "object" ||
    Array.isArray(op.parameters) ||
    !Object.values(op.parameters).every((x) => typeof x === "string")
  )
    throw new Error("Invalid canonical operation");
}
function u64(n: number): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(8);
  new DataView(bytes.buffer).setBigUint64(0, BigInt(n));
  return bytes;
}
// Rust BTreeMap orders UTF-8 bytes, not JavaScript UTF-16 code units.
export const sortedParameters = (op: Operation) =>
  Object.entries(op.parameters).sort(([a], [b]) => {
    const x = encoder.encode(a),
      y = encoder.encode(b);
    for (let i = 0; i < Math.min(x.length, y.length); i++)
      if (x[i] !== y[i]) return (x[i] ?? 0) - (y[i] ?? 0);
    return x.length - y.length;
  });
export async function operationDigest(op: Operation): Promise<Uint8Array<ArrayBuffer>> {
  validateOperation(op);
  const parts = [encoder.encode("VegetableOS/owner-approval/v1\0")];
  const field = (value: string) => {
    const b = encoder.encode(value);
    parts.push(u64(b.length), b);
  };
  [op.kind, op.node, op.target].forEach(field);
  parts.push(u64(Object.keys(op.parameters).length));
  sortedParameters(op).forEach(([k, v]) => {
    field(k);
    field(v);
  });
  parts.push(Uint8Array.from(op.id), u64(op.expires));
  const bytes = new Uint8Array(parts.reduce((n, b) => n + b.length, 0));
  let offset = 0;
  for (const p of parts) {
    bytes.set(p, offset);
    offset += p.length;
  }
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}
export const hex = (bytes: Uint8Array) => Array.from(bytes, (x) => x.toString(16).padStart(2, "0")).join("");
export async function verifiedChallenge(pending: Pending) {
  const digest = await operationDigest(pending.operation);
  if (!/^[a-f0-9]{64}$/.test(pending.digest) || hex(digest) !== pending.digest)
    throw new Error("Digest mismatch. Refusing to sign.");
  if (pending.operation.expires <= Date.now() / 1000 || pending.operation.expires > Date.now() / 1000 + 900)
    throw new Error("Operation expired or expiry exceeds fifteen minutes");
  return digest;
}

// Display-only escaping; the original bytes alone feed the digest.
// Unicode marks (\p{M}) include both variation-selector ranges.
export const visibleText = (value: string, identifier = false) =>
  value.replace(
    identifier
      ? /[^\x20-\x7E]/gu
      : /[\u00A0\u115F\u1160\u2000-\u200F\u202A-\u202F\u205F\u2060-\u2069\u2800\u3000\u3164\uFFA0\uFEFF\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{M}]/gu,
    (c) => `\\u{${c.codePointAt(0)?.toString(16).toUpperCase().padStart(4, "0")}}`,
  );
