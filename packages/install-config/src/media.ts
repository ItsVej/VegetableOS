import { configPartition, SIZE } from "./index";
export function crc32(b: Uint8Array): number {
  let crc = 0xffffffff;
  for (const n of b) {
    crc ^= n;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}
const equal = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => v === b[i]);
export async function locate(iso: Blob): Promise<number> {
  const len = iso.size,
    sectors = len / 512;
  if (len < 4096 || !Number.isSafeInteger(sectors)) throw new Error("Invalid ISO size.");
  const read = async (at: number, n: number) => new Uint8Array(await iso.slice(at, at + n).arrayBuffer());
  function num(b: Uint8Array, at: number, n = 8) {
    const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
    const value = n === 4 ? v.getUint32(at, true) : Number(v.getBigUint64(at, true));
    if (!Number.isSafeInteger(value)) throw new Error("GPT integer overflow.");
    return value;
  }
  async function header(lba: number) {
    if (lba < 1 || lba >= sectors) throw new Error("Invalid GPT location.");
    const b = await read(lba * 512, 512),
      size = num(b, 12, 4),
      crc = num(b, 16, 4);
    if (
      new TextDecoder().decode(b.slice(0, 8)) !== "EFI PART" ||
      num(b, 8, 4) !== 65536 ||
      size < 92 ||
      size > 512 ||
      num(b, 24) !== lba ||
      num(b, 32) >= sectors ||
      num(b, 40) > num(b, 48) ||
      num(b, 48) >= sectors
    )
      throw new Error("Invalid GPT header.");
    b.fill(0, 16, 20);
    if (crc32(b.slice(0, size)) !== crc) throw new Error("GPT header checksum mismatch.");
    return b;
  }
  async function entries(h: Uint8Array) {
    const count = num(h, 80, 4),
      size = num(h, 84, 4),
      start = num(h, 72);
    if (
      count < 3 ||
      count > 4096 ||
      size !== 128 ||
      start < 2 ||
      start >= sectors ||
      count * size > (sectors - start) * 512
    )
      throw new Error("Invalid GPT table.");
    const b = await read(start * 512, count * size);
    if (crc32(b) !== num(h, 88, 4)) throw new Error("GPT table checksum mismatch.");
    return b;
  }
  const h = await header(1),
    backup = num(h, 32);
  if (backup !== sectors - 1) throw new Error("GPT backup is not at end of ISO.");
  const e = await entries(h),
    bh = await header(backup);
  if (num(bh, 32) !== 1 || !equal(h.slice(40, 72), bh.slice(40, 72)) || !equal(e, await entries(bh)))
    throw new Error("GPT primary and backup disagree.");
  const t = e.slice(256, 384),
    start = num(t, 32),
    end = num(t, 40);
  if (
    !equal(
      t.slice(0, 16),
      new Uint8Array([
        0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
      ]),
    ) ||
    start < num(h, 40) ||
    end > num(h, 48) ||
    end - start + 1 !== SIZE / 512
  )
    throw new Error("Expected 16 MiB basic-data GPT partition 3.");
  for (let at = 0; at < e.length; at += 128) {
    if (at === 256 || e.slice(at, at + 16).every((v) => v === 0)) continue;
    const a = num(e, at + 32),
      b = num(e, at + 40);
    if (a > b || a < num(h, 40) || b > num(h, 48) || (a <= end && b >= start))
      throw new Error("Invalid or overlapping GPT partition.");
  }
  const boot = await read(start * 512, 512);
  if (new TextDecoder().decode(boot.slice(43, 54)) !== "VEGCONFIG  " || boot[510] !== 85 || boot[511] !== 170)
    throw new Error("Partition 3 is not VEGCONFIG FAT16.");
  return start * 512;
}
export interface OutputFile {
  write(data: Uint8Array<ArrayBuffer>): Promise<void>;
  close(): Promise<void>;
  abort(): Promise<void>;
  getFile(): Promise<Blob>;
}
// Source Blob slices refer to the original file; only a 1 MiB chunk and the
// fixed 16 MiB partition are materialized when a writable output is available.
export async function personalize(
  iso: Blob,
  text: string,
  output?: OutputFile,
  progress: (n: number) => void = () => {},
  signal?: AbortSignal,
) {
  let offset = 0;
  let partition: Uint8Array<ArrayBuffer> = new Uint8Array(0);
  const check = () => signal?.throwIfAborted();
  async function verify(saved: Blob) {
    check();
    if (saved.size !== iso.size || (await locate(saved)) !== offset)
      throw new Error("Saved ISO layout mismatch.");
    const bytes = await saved.slice(offset, offset + SIZE).arrayBuffer();
    const hash = async (b: BufferSource) => new Uint8Array(await crypto.subtle.digest("SHA-256", b));
    if (!equal(await hash(bytes), await hash(partition)))
      throw new Error("Saved partition checksum mismatch.");
    check();
  }
  try {
    check();
    offset = await locate(iso);
    partition = await configPartition(text);
    check();
    if (!output) {
      const blob = new Blob([iso.slice(0, offset), partition, iso.slice(offset + SIZE)], {
        type: "application/octet-stream",
      });
      await verify(blob);
      progress(1);
      return blob;
    }
    for (const [a, end] of [
      [0, offset],
      [offset + SIZE, iso.size],
    ]) {
      check();
      if (a === offset + SIZE) {
        await output.write(partition);
        progress((offset + SIZE) / iso.size);
      }
      for (let at = a as number; at < (end as number); at += 1024 * 1024) {
        check();
        const bytes = new Uint8Array(
          await iso.slice(at, Math.min(at + 1024 * 1024, end as number)).arrayBuffer(),
        );
        check();
        await output.write(bytes);
        progress(Math.min(1, (at + bytes.length) / iso.size));
      }
    }
    check();
    await output.close();
    await verify(await output.getFile());
    return undefined;
  } catch (error) {
    if (output) {
      try {
        await output.abort();
      } catch {
        /* Already closed or aborted. */
      }
    }
    throw error;
  } finally {
    partition.fill(0);
  }
}
