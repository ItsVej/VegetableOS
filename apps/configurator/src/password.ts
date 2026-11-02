// SHA-512 crypt ($6$), 5000 rounds. WebCrypto keeps hashing local to the browser.
export async function passwordHash(password: string, salt?: string): Promise<string> {
  const alphabet = "./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
  salt ??= Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => alphabet[b & 63]).join("");
  const enc = new TextEncoder(),
    p = enc.encode(password),
    s = enc.encode(salt);
  const cat = (...arrays: Uint8Array[]) => {
    const result = new Uint8Array(arrays.reduce((n, a) => n + a.length, 0));
    let at = 0;
    for (const a of arrays) {
      result.set(a, at);
      at += a.length;
    }
    return result;
  };
  const hash = async (...arrays: Uint8Array[]) =>
    new Uint8Array(await crypto.subtle.digest("SHA-512", cat(...arrays)));
  const repeat = (a: Uint8Array, n: number) => Uint8Array.from({ length: n }, (_, i) => a[i % a.length] ?? 0);
  let b = await hash(p, s, p);
  const initial = [p, s, repeat(b, p.length)];
  for (let n = p.length; n > 0; n >>= 1) initial.push(n & 1 ? b : p);
  b = await hash(...initial);
  const dp = repeat(await hash(repeat(p, p.length * p.length)), p.length);
  const ds = repeat(await hash(repeat(s, s.length * (16 + (b[0] ?? 0)))), s.length);
  for (let i = 0; i < 5000; i++) {
    const parts = [i & 1 ? dp : b];
    if (i % 3) parts.push(ds);
    if (i % 7) parts.push(dp);
    parts.push(i & 1 ? b : dp);
    b = await hash(...parts);
  }
  const order = [
    [0, 21, 42],
    [22, 43, 1],
    [44, 2, 23],
    [3, 24, 45],
    [25, 46, 4],
    [47, 5, 26],
    [6, 27, 48],
    [28, 49, 7],
    [50, 8, 29],
    [9, 30, 51],
    [31, 52, 10],
    [53, 11, 32],
    [12, 33, 54],
    [34, 55, 13],
    [56, 14, 35],
    [15, 36, 57],
    [37, 58, 16],
    [59, 17, 38],
    [18, 39, 60],
    [40, 61, 19],
    [62, 20, 41],
  ];
  let out = "";
  for (const [x, y, z] of order) {
    let n = ((b[x ?? 0] ?? 0) << 16) | ((b[y ?? 0] ?? 0) << 8) | (b[z ?? 0] ?? 0);
    for (let i = 0; i < 4; i++) {
      out += alphabet[n & 63];
      n >>>= 6;
    }
  }
  let n = b[63] ?? 0;
  for (let i = 0; i < 2; i++) {
    out += alphabet[n & 63];
    n >>>= 6;
  }
  return `$6$${salt}$${out}`;
}
