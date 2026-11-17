import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  configPartition,
  encodeConfig,
  importHub,
  parseConfig,
  validOwnerUsername,
  validatePublicKeys,
} from "./index";
import { crc32, locate, personalize } from "./media";

const root = new URL("../../../crates/veg-common/tests/fixtures/", import.meta.url);
const fixture = (name: string) => readFileSync(new URL(name, root), "utf8");
const vectors = JSON.parse(fixture("browser-parity.json")) as { input: string; sha256: string }[];
describe("shared Rust browser parity contract", () => {
  for (const v of vectors)
    it(`matches all 16 MiB for ${v.input}`, async () => {
      const b = await configPartition(fixture(v.input));
      expect(createHash("sha256").update(b).digest("hex")).toBe(fixture(v.sha256).trim());
    });
  it("preserves UTF-8 bytes, comments and ordering", async () => {
    const s = `${fixture("vegos.toml")}\n# UTF-8 café\n`;
    const b = await configPartition(s);
    expect(new TextDecoder().decode(b.slice(97 * 512, 97 * 512 + new TextEncoder().encode(s).length))).toBe(
      s,
    );
  });
  it("rejects invalid schema without reflecting secrets", () => {
    for (const s of [
      fixture("vegos.toml").replace(
        'target = "blank"',
        'target = { rule = {bus = "nvme", min_size = 1073741824, max_size = 2000000000, model = "SECRET"}, wipe = false }',
      ),
      fixture("fleet-v2.toml").replace("use_cap = 2", "use_cap = 0"),
      `${fixture("vegos.toml")}\nunknown = "SECRET"`,
    ]) {
      expect(() => parseConfig(s)).toThrow(/Check/);
      try {
        parseConfig(s);
      } catch (e) {
        expect((e as Error).message).not.toContain("SECRET");
      }
    }
  });
  it("accepts force wipe on targets", () => {
    const largest = parseConfig(
      fixture("vegos.toml").replace(
        'target = "blank"',
        'target = { version = 1, largest = "internal-ssd", wipe = true, force = true }',
      ),
    );
    expect((largest.install as Record<string, unknown>).target).toEqual({
      version: 1,
      largest: "internal-ssd",
      wipe: true,
      force: true,
    });
    const serial = parseConfig(
      fixture("vegos.toml").replace('target = "blank"', 'target = { serial = "DISK-123", force = true }'),
    );
    expect((serial.install as Record<string, unknown>).target).toEqual({
      serial: "DISK-123",
      force: true,
    });
    expect(() =>
      parseConfig(
        fixture("vegos.toml").replace(
          'target = "blank"',
          'target = { version = 1, largest = "internal-ssd", wipe = true, force = "yes" }',
        ),
      ),
    ).toThrow(/Check target\.force/);
  });
  it("imports setup hub blocks and checks fleet binding", () => {
    const c = parseConfig(fixture("fleet-v2.toml"));
    const block = `fleet_id = "${(c.fleet as { id: string }).id}"\n${fixture("fleet-v2.toml").split("[hub]")[1] ? `[cloudflare]${fixture("fleet-v2.toml").split("[hub]")[1]}` : ""}`;
    expect(importHub(block)).toEqual(c.hub);
    expect(() => importHub(block, "00000000-0000-0000-0000-000000000000")).toThrow();
    expect(parseConfig(encodeConfig(c))).toEqual(c);
  });
});
// Same small hybrid layout as crates/veg-cli/src/iso/tests.rs; no ISO artifact.
function isoFixture() {
  const size = 16 * 1024 * 1024,
    start = 2048,
    sectors = 40000;
  const b = new Uint8Array(sectors * 512),
    v = new DataView(b.buffer),
    enc = new TextEncoder();
  const num = (at: number, n: number, wide = true) =>
    wide ? v.setBigUint64(at, BigInt(n), true) : v.setUint32(at, n, true);
  const table = new Uint8Array(128 * 128),
    tv = new DataView(table.buffer);
  table.set(
    [0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7],
    256,
  );
  tv.setBigUint64(288, BigInt(start), true);
  tv.setBigUint64(296, BigInt(start + size / 512 - 1), true);
  b.set(table, 1024);
  b.set(table, (sectors - 33) * 512);
  for (const [lba, other, t] of [
    [1, sectors - 1, 2],
    [sectors - 1, 1, sectors - 33],
  ]) {
    const at = (lba as number) * 512;
    b.set(enc.encode("EFI PART"), at);
    num(at + 8, 65536, false);
    num(at + 12, 92, false);
    num(at + 24, lba as number);
    num(at + 32, other as number);
    num(at + 40, 34);
    num(at + 48, sectors - 34);
    num(at + 72, t as number);
    num(at + 80, 128, false);
    num(at + 84, 128, false);
    num(at + 88, crc32(table), false);
    num(at + 16, crc32(b.slice(at, at + 92)), false);
  }
  b.set(enc.encode("VEGCONFIG  "), start * 512 + 43);
  b.set([85, 170], start * 512 + 510);
  return { b, offset: start * 512, size };
}
it("changes only VEGCONFIG and streaming matches Blob output", async () => {
  const { b, offset, size } = isoFixture(),
    source = new Blob([b]),
    text = fixture("vegos.toml");
  expect(await locate(source)).toBe(offset);
  const blob = await personalize(source, text);
  const result = new Uint8Array((await blob?.arrayBuffer()) as ArrayBuffer);
  expect(createHash("sha256").update(result.slice(0, offset)).digest("hex")).toBe(
    createHash("sha256").update(b.slice(0, offset)).digest("hex"),
  );
  expect(
    createHash("sha256")
      .update(result.slice(offset + size))
      .digest("hex"),
  ).toBe(
    createHash("sha256")
      .update(b.slice(offset + size))
      .digest("hex"),
  );
  const chunks: Uint8Array[] = [];
  let closed = false;
  await personalize(source, text, {
    write: async (b) => {
      chunks.push(b.slice());
    },
    getFile: async () => new Blob(chunks as BlobPart[]),
    close: async () => {
      closed = true;
    },
    abort: async () => {
      throw new Error("Unexpected abort");
    },
  });
  expect(closed).toBe(true);
  expect(
    createHash("sha256")
      .update(new Uint8Array(await new Blob(chunks as BlobPart[]).arrayBuffer()))
      .digest("hex"),
  ).toBe(createHash("sha256").update(result).digest("hex"));
});
it("rejects GPT corruption before output", async () => {
  const { b } = isoFixture();
  b[528] = (b[528] ?? 0) ^ 1;
  await expect(personalize(new Blob([b]), fixture("vegos.toml"))).rejects.toThrow(/checksum/);
});
it("aborts output on write failure", async () => {
  let aborted = false;
  await expect(
    personalize(new Blob([isoFixture().b]), fixture("vegos.toml"), {
      write: async () => {
        throw new Error("disk full");
      },
      getFile: async () => new Blob(),
      close: async () => {},
      abort: async () => {
        aborted = true;
      },
    }),
  ).rejects.toThrow("disk full");
  expect(aborted).toBe(true);
});
for (const line of fixture("iso-rejections.v1.txt")
  .split("\n")
  .filter((l) => l && !l.startsWith("#"))) {
  const [name, mutations, repair, truncate] = line.split("|") as [string, string, string, string];
  it(`rejects shared Rust GPT vector: ${name}`, async () => {
    const { b } = isoFixture(),
      v = new DataView(b.buffer);
    for (const mutation of mutations === "-" ? [] : mutations.split(",")) {
      const [at, width, value] = mutation.split(":").map(Number) as [number, number, number];
      if (width === 8) v.setBigUint64(at, BigInt(value), true);
      else if (width === 4) v.setUint32(at, value, true);
      else if (width === 2) v.setUint16(at, value, true);
      else b[at] = value;
    }
    if (repair.includes("tables")) {
      for (const [at, table] of [
        [512, 1024],
        [39999 * 512, 39967 * 512],
      ])
        v.setUint32((at as number) + 88, crc32(b.slice(table as number, (table as number) + 16384)), true);
    }
    if (repair.includes("headers")) {
      for (const at of [512, 39999 * 512]) {
        v.setUint32(at + 16, 0, true);
        const size = v.getUint32(at + 12, true);
        if (size <= 512) v.setUint32(at + 16, crc32(b.slice(at, at + size)), true);
      }
    }
    const blob = new Blob([b]).slice(0, Number(truncate) || b.length);
    await expect(locate(blob)).rejects.toThrow();
  });
}

for (const v of JSON.parse(fixture("schema-vectors.json")) as {
  name: string;
  input: string;
  accept: boolean;
}[]) {
  it(`shared schema: ${v.name}`, async () => {
    let accepted = false;
    try {
      const c = parseConfig(v.input);
      await validatePublicKeys(c);
      accepted = true;
    } catch {
      /* Expected rejection. */
    }
    expect(accepted).toBe(v.accept);
  });
}

it("cancels a streaming copy, aborts output and does not close it", async () => {
  const controller = new AbortController();
  let aborted = false,
    closed = false;
  await expect(
    personalize(
      new Blob([isoFixture().b]),
      fixture("vegos.toml"),
      {
        write: async () => {
          controller.abort();
        },
        close: async () => {
          closed = true;
        },
        abort: async () => {
          aborted = true;
        },
        getFile: async () => new Blob(),
      },
      () => {},
      controller.signal,
    ),
  ).rejects.toMatchObject({ name: "AbortError" });
  expect(aborted).toBe(true);
  expect(closed).toBe(false);
});
it("reopens output and rejects a corrupted saved partition", async () => {
  const chunks: Uint8Array[] = [];
  let reopened = false;
  const progress: number[] = [];
  await expect(
    personalize(
      new Blob([isoFixture().b]),
      fixture("vegos.toml"),
      {
        write: async (b) => {
          chunks.push(b.slice());
        },
        close: async () => {},
        abort: async () => {},
        getFile: async () => {
          reopened = true;
          const b = new Uint8Array(await new Blob(chunks as BlobPart[]).arrayBuffer());
          b[2048 * 512 + 1000] = 1;
          return new Blob([b]);
        },
      },
      (n) => progress.push(n),
    ),
  ).rejects.toThrow(/checksum/);
  expect(reopened).toBe(true);
  expect(progress.at(-1)).toBe(1);
  expect(progress.every((n, i) => i === 0 || n >= (progress[i - 1] ?? 0))).toBe(true);
});

it("refuses Fedora system group names as owner usernames", () => {
  for (const name of ["wheel", "users", "kvm", "video", "input", "render", "audio", "disk"]) {
    expect(validOwnerUsername(name)).toBe(false);
  }
});
