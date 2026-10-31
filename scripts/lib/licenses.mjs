// SPDX licence allow-list and expression evaluation for the JS licence gate.
// The allow-list is limited to licences actually present in pnpm-lock.yaml. Entries beyond deny.toml:
//   MIT-0, BlueOak-1.0.0: permissive.
//   Unlicense: public-domain dedication (isbot).
//   MPL-2.0: file-level copyleft, depended on unmodified at build time (lightningcss via Tailwind).
//   CC-BY-4.0: data, not code (caniuse-lite browser data); attribution satisfied by its package metadata.
// Python-2.0: permissive argparse parser, unmodified build dependency of openapi-typescript.
// 0BSD: permissive TypeScript runtime helpers (tslib, via Radix).
// Unknown syntax fails closed.

export const allowed = new Set([
  "MIT",
  "Python-2.0",
  "0BSD",
  "MIT-0",
  "Apache-2.0",
  "ISC",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "CC0-1.0",
  "BlueOak-1.0.0",
  "Unlicense",
  "MPL-2.0",
  "CC-BY-4.0",
]);

// Grammar: expr := term ("OR" term)* ; term := factor ("AND" factor)* ; factor := ID | "(" expr ")"
export function satisfiable(expression) {
  const tokens = expression.match(/\(|\)|[^\s()]+/g) ?? [];
  let i = 0;
  const fail = () => {
    throw new Error(`unparseable licence expression: ${expression}`);
  };
  const factor = () => {
    const t = tokens[i++];
    if (t === "(") {
      const v = expr();
      if (tokens[i++] !== ")") fail();
      return v;
    }
    if (t === undefined || t === ")" || t === "AND" || t === "OR" || t === "WITH") fail();
    return allowed.has(t);
  };
  const term = () => {
    let v = factor();
    while (tokens[i] === "AND") {
      i++;
      v = factor() && v;
    }
    return v;
  };
  const expr = () => {
    let v = term();
    while (tokens[i] === "OR") {
      i++;
      v = term() || v;
    }
    return v;
  };
  const result = expr();
  if (i !== tokens.length) fail();
  return result;
}
