import assert from "node:assert/strict";
import { test } from "node:test";
import { satisfiable } from "./check-js-licenses.mjs";

test("simple and OR expressions", () => {
  assert.equal(satisfiable("MIT"), true);
  assert.equal(satisfiable("MIT OR Apache-2.0"), true);
  assert.equal(satisfiable("GPL-3.0"), false);
});

test("AND binds tighter than OR, and parentheses are respected", () => {
  assert.equal(satisfiable("(MIT OR Apache-2.0) AND GPL-3.0"), false);
  assert.equal(satisfiable("MIT OR (Apache-2.0 AND GPL-3.0)"), true);
  assert.equal(satisfiable("GPL-3.0 OR MIT AND ISC"), true);
  assert.equal(satisfiable("GPL-3.0 AND MIT OR ISC"), true);
  assert.equal(satisfiable("GPL-3.0 AND (MIT OR ISC)"), false);
});

test("unknown syntax fails closed", () => {
  assert.throws(() => satisfiable("MIT WITH Classpath-exception-2.0"));
  assert.throws(() => satisfiable("(MIT"));
  assert.throws(() => satisfiable("MIT OR"));
});
