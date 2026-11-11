import { parse, stringify } from "smol-toml";
export const SIZE = 16 * 1024 * 1024;
export type Table = Record<string, unknown>;
export class ValidationError extends Error {
  constructor(
    public readonly field: string,
    message = `Check ${field}.`,
  ) {
    super(message);
  }
}
const fail = (field: string, message?: string): never => {
  throw new ValidationError(field, message);
};
function table(value: unknown, keys: string[], field: string): Table {
  if (!value || typeof value !== "object" || Array.isArray(value)) return fail(field);
  const t = value as Table;
  if (Object.keys(t).some((k) => !keys.includes(k))) fail(field);
  return t;
}
const text = (v: unknown, max = 256): v is string =>
  typeof v === "string" &&
  v.trim().length > 0 &&
  new TextEncoder().encode(v).length <= max &&
  !Array.from(v).some((c) => c.charCodeAt(0) < 32 || (c.charCodeAt(0) >= 127 && c.charCodeAt(0) <= 159));
const uuid = (v: unknown) => typeof v === "string" && /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(v);
const hex = (v: unknown, min = 64, max = min) =>
  typeof v === "string" && v.length >= min && v.length <= max && v.length % 2 === 0 && /^[0-9a-f]+$/.test(v);
function dns(v: unknown, fqdn = false): v is string {
  return (
    typeof v === "string" &&
    v.length <= 253 &&
    (!fqdn || v.includes(".")) &&
    !/^[0-9.]+$/.test(v) &&
    v.split(".").every((p) => /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(p))
  );
}
const integer = (v: unknown, min: number, max: number): v is number =>
  typeof v === "number" && Number.isSafeInteger(v) && v >= min && v <= max;
function hostname(v: unknown) {
  return dns(v) && v.length <= 64;
}
export function validateTarget(v: unknown): void {
  if (v === "blank") return;
  const t = table(v, ["serial", "rule", "wipe", "version", "largest", "force"], "install.target");
  if ("force" in t && typeof t.force !== "boolean") fail("target.force");
  const nonForceKeys = Object.keys(t).filter((k) => k !== "force");
  if ("largest" in t) {
    if (nonForceKeys.length !== 3 || t.version !== 1 || t.largest !== "internal-ssd" || t.wipe !== true)
      fail("target.largest", "Check target.largest (version = 1, largest = internal-ssd, wipe = true).");
    return;
  }
  if ("serial" in t) {
    if (nonForceKeys.length !== 1 || !text(t.serial)) fail("target.serial");
    return;
  }
  if (Object.keys(t).some((k) => !["rule", "wipe", "force"].includes(k))) fail("target.rule");
  const r = table(t.rule, ["bus", "min_size", "max_size", "model"], "target.rule");
  if (t.wipe !== true) fail("target.rule.wipe");
  if (!["usb", "sata", "nvme", "scsi", "virtio"].includes(String(r.bus))) fail("target.rule.bus");
  if (!integer(r.min_size, 2 ** 30, 2 ** 50)) fail("target.rule.min_size");
  if (!integer(r.max_size, r.min_size as number, 2 ** 50)) fail("target.rule.max_size");
  if (!text(r.model)) fail("target.rule.model");
}
function owner(v: unknown) {
  const t = table(v, ["ssh_keys", "github", "username", "password_hash"], "owner");
  if (!Array.isArray(t.ssh_keys) || t.ssh_keys.length < 1 || t.ssh_keys.length > 1024) fail("owner.ssh_keys");
  if (t.username !== undefined && !validOwnerUsername(t.username)) fail("owner.username");
  if (
    t.password_hash !== undefined &&
    (typeof t.password_hash !== "string" ||
      !/^\$(?:6\$[./a-zA-Z0-9]{1,16}\$[./a-zA-Z0-9]{86}|y\$[./a-zA-Z0-9]+\$[./a-zA-Z0-9]+\$[./a-zA-Z0-9]{43})$/.test(
        t.password_hash,
      ))
  )
    fail("owner.password_hash");
  const unique = new Set<string>();
  for (const key of t.ssh_keys as unknown[]) {
    validateKey(key);
    unique.add((key as string).trim().split(/\s+/).slice(0, 2).join(" "));
  }
  if (unique.size > 8) fail("owner.ssh_keys", "Check owner.ssh_keys (maximum 8 unique keys).");
  if (
    t.github !== undefined &&
    (typeof t.github !== "string" ||
      !/^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,37}[a-zA-Z0-9])?$/.test(t.github) ||
      t.github.includes("--"))
  )
    fail("owner.github");
}
// Parse the OpenSSH wire framing before accepting a public key. EC points are
// checked by WebCrypto in validatePublicKeys before any image is written.
function validateKey(v: unknown) {
  if (
    typeof v !== "string" ||
    v.length > 16384 ||
    Array.from(v.trim()).some((c) => c !== "\t" && (c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127))
  )
    fail("owner.ssh_keys");
  const [kind = "", body = ""] = (v as string).trim().split(/\s+/);
  if (
    !kind ||
    !body ||
    ![
      "ssh-ed25519",
      "ssh-rsa",
      "ecdsa-sha2-nistp256",
      "ecdsa-sha2-nistp384",
      "ecdsa-sha2-nistp521",
      "sk-ssh-ed25519@openssh.com",
      "sk-ecdsa-sha2-nistp256@openssh.com",
    ].includes(kind)
  )
    fail("owner.ssh_keys");
  let bytes: Uint8Array;
  try {
    bytes = Uint8Array.from(atob(body as string), (c) => c.charCodeAt(0));
    if (btoa(String.fromCharCode(...bytes)) !== body) fail("owner.ssh_keys");
  } catch {
    return fail("owner.ssh_keys");
  }
  const parts: Uint8Array[] = [];
  for (let at = 0; at < bytes.length; ) {
    if (at + 4 > bytes.length) fail("owner.ssh_keys");
    const n = new DataView(bytes.buffer).getUint32(at);
    at += 4;
    if (n > bytes.length - at) fail("owner.ssh_keys");
    parts.push(bytes.slice(at, at + n));
    at += n;
  }
  if (new TextDecoder().decode(parts[0]) !== kind) fail("owner.ssh_keys");
  const sk = kind.startsWith("sk-");
  if (kind.includes("ed25519") && (parts.length !== (sk ? 3 : 2) || parts[1]?.length !== 32))
    fail("owner.ssh_keys");
  if (kind === "ssh-rsa") {
    const e = parts[1],
      n = parts[2];
    if (
      parts.length !== 3 ||
      !e?.length ||
      !n?.length ||
      e.length > 9 ||
      n.length > 2049 ||
      (n[n.length - 1] as number) % 2 !== 1 ||
      (e[e.length - 1] as number) % 2 !== 1
    )
      fail("owner.ssh_keys");
    const positive = n?.[0] === 0 ? n.slice(1) : n;
    const bits = (positive?.length ?? 0) * 8 - Math.clz32(positive?.[0] ?? 0) + 24;
    if (bits < 2048 || bits > 16384 || (e?.length === 1 && (e[0] as number) < 3)) fail("owner.ssh_keys");
  }
  if (kind.includes("ecdsa")) {
    const curve = new TextDecoder().decode(parts[1]);
    if (
      !["nistp256", "nistp384", "nistp521"].includes(curve) ||
      !kind.includes(curve) ||
      parts.length !== (sk ? 4 : 3)
    )
      fail("owner.ssh_keys");
  }
  return { kind, parts };
}
export async function validatePublicKeys(c: Table) {
  const profile = c.version === 2 ? (c.fleet as Table) : c;
  for (const key of (profile.owner as Table).ssh_keys as string[]) {
    const { kind, parts } = validateKey(key);
    if (kind.includes("ecdsa")) {
      const curve = new TextDecoder().decode(parts[1]).replace("nistp", "P-");
      try {
        await crypto.subtle.importKey(
          "raw",
          parts[2] as Uint8Array<ArrayBuffer>,
          { name: "ECDSA", namedCurve: curve },
          false,
          ["verify"],
        );
      } catch {
        fail("owner.ssh_keys", "Check owner.ssh_keys EC point.");
      }
    }
  }
}
function network(v: unknown) {
  if (v === undefined) return;
  const t = table(v, ["wifi"], "network");
  if (t.wifi === undefined) return;
  const w = table(t.wifi, ["ssid", "passphrase"], "network.wifi");
  if (!text(w.ssid, 32)) fail("network.wifi.ssid");
  if (
    typeof w.passphrase !== "string" ||
    !(/^[\x20-\x7e]{8,63}$/.test(w.passphrase) || /^[a-fA-F0-9]{64}$/.test(w.passphrase))
  )
    fail("network.wifi.passphrase");
}
function cloudflare(v: unknown) {
  const t = table(
    v,
    ["tunnel_id", "credentials_json", "ssh_hostname", "access_team", "access_aud"],
    "hub block",
  );
  if (
    !uuid(t.tunnel_id) ||
    !dns(t.ssh_hostname, true) ||
    !(typeof t.access_team === "string" && /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(t.access_team)) ||
    String(t.access_team).includes(".") ||
    !hex(t.access_aud)
  )
    fail("hub block");
  let j: Table;
  try {
    j = table(
      JSON.parse(String(t.credentials_json)),
      ["AccountTag", "TunnelID", "TunnelSecret", "Endpoint"],
      "hub credentials",
    );
  } catch {
    return fail("hub credentials");
  }
  if (
    j.TunnelID !== t.tunnel_id ||
    !/^[a-fA-F0-9]{32}$/.test(String(j.AccountTag)) ||
    !/^[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=$/.test(String(j.TunnelSecret)) ||
    (j.Endpoint !== undefined && typeof j.Endpoint !== "string")
  )
    fail("hub credentials");
}
function validHub(value: unknown): boolean {
  if (typeof value !== "string" || !value || /[\s/@?#]/.test(value)) return false;
  try {
    if (value.includes(":") && !value.startsWith("[")) {
      new URL(`http://[${value}]`);
      return true;
    }
  } catch {
    /* Try a hostname or IPv4 with an optional port below. */
  }
  try {
    const u = new URL(`http://${value}`);
    if (u.port && !integer(Number(u.port), 1, 65535)) return false;
    if (value.endsWith(":0") || value.endsWith(":")) return false;
    if (u.hostname.startsWith("[")) return true;
    const host = value.split(":")[0] ?? "";
    return (
      (/^(\d{1,3}\.){3}\d{1,3}$/.test(host) &&
        host.split(".").every((p) => Number(p) <= 255 && (p === "0" || !p.startsWith("0")))) ||
      dns(host)
    );
  } catch {
    return false;
  }
}
export function parseConfig(input: string): Table {
  if (new TextEncoder().encode(input).length > 1024 * 1024)
    fail("config", "Check config size (maximum 1 MiB).");
  let c: Table;
  try {
    // Keep TOML integers distinguishable from floats (1.0 is not a schema integer).
    const convert = (v: unknown): unknown => {
      if (typeof v === "number") fail("integer fields");
      if (typeof v === "bigint") {
        if (v > BigInt(Number.MAX_SAFE_INTEGER) || v < BigInt(Number.MIN_SAFE_INTEGER)) fail("integer range");
        return Number(v);
      }
      if (Array.isArray(v)) return v.map(convert);
      if (v && typeof v === "object")
        return Object.fromEntries(Object.entries(v).map(([k, n]) => [k, convert(n)]));
      return v;
    };
    c = convert(parse(input, { integersAsBigInt: true })) as Table;
  } catch {
    return fail("vegos.toml syntax");
  }
  if (c.version === 1) {
    table(c, ["version", "machine", "owner", "install", "network", "cloudflare", "adoption"], "config");
    const m = table(c.machine, ["hostname", "role"], "machine");
    if (!hostname(m.hostname) || !["hub", "node"].includes(String(m.role))) fail("machine");
    owner(c.owner);
    validateTarget(table(c.install, ["target"], "install").target);
    network(c.network);
    if (c.cloudflare !== undefined) {
      if (m.role !== "hub") fail("cloudflare", "Check cloudflare (hub only).");
      cloudflare(c.cloudflare);
    }
    if (m.role === "node") {
      const a = table(c.adoption, ["hub", "pairing_secret"], "adoption");
      if (!validHub(a.hub)) fail("adoption.hub");
      if (!text(a.pairing_secret, 1024) || (a.pairing_secret as string).length < 16)
        fail("adoption.pairing_secret");
    } else if (c.adoption !== undefined) fail("adoption", "Check adoption (node only).");
  } else if (c.version === 2) {
    table(c, ["version", "fleet", "join", "hub", "claim"], "config");
    const f = table(
      c.fleet,
      ["id", "owner", "install", "network", "naming", "owner_passkey", "overrides"],
      "fleet",
    );
    if (!uuid(f.id)) fail("fleet.id");
    owner(f.owner);
    validateTarget(table(f.install, ["target"], "fleet.install").target);
    network(f.network);
    if (f.naming !== undefined) {
      const n = table(f.naming, ["prefix"], "fleet.naming");
      if (!hostname(n.prefix) || String(n.prefix).includes(".") || String(n.prefix).length > 16)
        fail("fleet.naming.prefix");
    }
    if (f.owner_passkey !== undefined) {
      const p = table(f.owner_passkey, ["cose_key", "rp_id", "origin"], "fleet.owner_passkey");
      if (!hex(p.cose_key, 2, 8192) || !dns(p.rp_id) || typeof p.origin !== "string")
        fail("fleet.owner_passkey");
      let u: URL;
      try {
        u = new URL(p.origin as string);
      } catch {
        return fail("fleet.owner_passkey.origin");
      }
      if (
        u.protocol !== "https:" ||
        u.origin !== p.origin ||
        !dns(u.host) ||
        !(u.hostname === p.rp_id || u.hostname.endsWith(`.${p.rp_id}`))
      )
        fail("fleet.owner_passkey.origin");
    }
    if (f.overrides !== undefined) {
      if (!Array.isArray(f.overrides) || f.overrides.length > 1024) fail("fleet.overrides");
      const seen = new Set<string>();
      for (const o of f.overrides as unknown[]) {
        const t = table(o, ["serial", "dmi", "hostname", "target"], "fleet.overrides");
        if ("serial" in t === "dmi" in t || !text(t.serial ?? t.dmi))
          fail("fleet.overrides", "Check override selector.");
        const id = `${"serial" in t ? "serial" : "dmi"}:${t.serial ?? t.dmi}`;
        if (seen.has(id)) fail("fleet.overrides", "Check duplicate override.");
        seen.add(id);
        if (t.hostname !== undefined && !hostname(t.hostname))
          fail("fleet.overrides", "Check override hostname.");
        if (t.target !== undefined) {
          try {
            validateTarget(t.target);
          } catch {
            fail("fleet.overrides");
          }
        }
      }
    }
    const j = table(c.join, ["secret", "expires_at", "use_cap"], "join");
    if (!hex(j.secret)) fail("join.secret");
    if (!integer(j.expires_at, 1, 253402300799)) fail("join.expires_at");
    if (!integer(j.use_cap, 1, 1000000)) fail("join.use_cap");
    if ((c.hub === undefined) === (c.claim === undefined)) fail("hub/claim (exactly one required)");
    if (c.hub !== undefined) cloudflare(c.hub);
    else {
      const cl = table(c.claim, ["dmi_uuid", "serial", "claimed_at", "hub_public_key"], "claim");
      if (
        !text(cl.serial) ||
        !integer(cl.claimed_at, 1, Number.MAX_SAFE_INTEGER) ||
        !hex(cl.hub_public_key) ||
        (cl.dmi_uuid !== undefined &&
          (!uuid(cl.dmi_uuid) ||
            [
              "00000000-0000-0000-0000-000000000000",
              "ffffffff-ffff-ffff-ffff-ffffffffffff",
              "03000200-0400-0500-0006-000700080009",
            ].includes(String(cl.dmi_uuid))))
      )
        fail("claim");
    }
  } else fail("version");
  return c;
}
export function encodeConfig(config: Table): string {
  const s = stringify(config);
  parseConfig(s);
  return s;
}
export function importHub(input: string, fleetId?: string): Table {
  let b: Table;
  try {
    b = parse(input) as Table;
  } catch {
    return fail("hub block syntax");
  }
  table(b, ["fleet_id", "cloudflare"], "hub block");
  if (!uuid(b.fleet_id) || (fleetId !== undefined && b.fleet_id !== fleetId)) fail("hub block fleet ID");
  cloudflare(b.cloudflare);
  return b.cloudflare as Table;
}
export async function configPartition(input: string): Promise<Uint8Array<ArrayBuffer>> {
  const c = parseConfig(input);
  await validatePublicKeys(c);
  const data = new TextEncoder().encode(input),
    b = new Uint8Array(SIZE),
    view = new DataView(b.buffer);
  const put = (at: number, s: string) => b.set(new TextEncoder().encode(s), at);
  const word = (at: number, n: number) => view.setUint16(at, n, true);
  b.set([0xeb, 0x3c, 0x90]);
  put(3, c.version === 2 ? "VEGOS2  " : "VEGOS1  ");
  if (c.version === 2) b.set(new Uint8Array(await crypto.subtle.digest("SHA-256", data)), 62);
  word(11, 512);
  b[13] = 4;
  word(14, 1);
  b[16] = 2;
  word(17, 512);
  word(19, 32768);
  b[21] = 0xf8;
  word(22, 32);
  word(24, 32);
  word(26, 64);
  b[36] = 0x80;
  b[38] = 0x29;
  view.setUint32(39, 0x56454731, true);
  put(43, "VEGCONFIG  ");
  put(54, "FAT16   ");
  b.set([0x55, 0xaa], 510);
  const clusters = Math.ceil(data.length / 2048);
  for (const start of [512, 33 * 512]) {
    word(start, 0xfff8);
    word(start + 2, 0xffff);
    for (let i = 0; i < clusters; i++) word(start + (i + 2) * 2, i + 1 === clusters ? 0xffff : i + 3);
  }
  const root = 65 * 512;
  put(root, "VEGCONFIG  ");
  b[root + 11] = 8;
  const alias = "VEGOS~1 TOM";
  let checksum = 0;
  for (const ch of alias) checksum = (((checksum & 1) << 7) + (checksum >> 1) + ch.charCodeAt(0)) & 255;
  const lfn = root + 32;
  b[lfn] = 0x41;
  b[lfn + 11] = 15;
  b[lfn + 13] = checksum;
  const chars = [...Array.from("vegos.toml", (c) => c.charCodeAt(0)), 0, 65535, 65535];
  [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30].forEach((at, i) => {
    word(lfn + at, chars[i] as number);
  });
  const entry = root + 64;
  put(entry, alias);
  b[entry + 11] = 32;
  for (const at of [16, 18, 24]) word(entry + at, 33);
  word(entry + 26, clusters ? 2 : 0);
  view.setUint32(entry + 28, data.length, true);
  b.set(data, 97 * 512);
  return b;
}

export function validOwnerUsername(s: unknown): boolean {
  return (
    typeof s === "string" &&
    /^[a-z_][a-z0-9_-]{0,31}$/.test(s) &&
    !s.startsWith("veg-") &&
    !s.startsWith("vegetableos") &&
    ![
      "wheel",
      "users",
      "kvm",
      "video",
      "input",
      "audio",
      "disk",
      "tty",
      "kmem",
      "mem",
      "cdrom",
      "tape",
      "dialout",
      "lock",
      "utmp",
      "utempter",
      "render",
      "sgx",
      "tss",
      "printadmin",
      "systemd-journal",
      "systemd-coredump",
      "systemd-oom",
      "systemd-timesync",
      "ssh_keys",
      "unbound",
      "nfsnobody",
      "rpc",
      "rpcuser",
      "dnsmasq",
      "qemu",
      "libvirt",
      "libvirt-qemu",
      "tcpdump",
      "nm-openconnect",
      "nm-openvpn",
      "root",
      "bin",
      "daemon",
      "adm",
      "lp",
      "sync",
      "shutdown",
      "halt",
      "mail",
      "operator",
      "games",
      "ftp",
      "nobody",
      "dbus",
      "sshd",
      "systemd-network",
      "systemd-resolve",
      "chrony",
      "polkitd",
      "incus",
      "cloudflared",
      "garm",
    ].includes(s)
  );
}
