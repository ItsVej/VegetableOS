import { execFileSync } from "node:child_process";
import { expect, it } from "vitest";
import { passwordHash } from "./password";
it("matches local SHA-512 crypt vectors, including Unicode", async () => {
  for (const password of ["test", "longer password", "péa 🌱", "a".repeat(100)]) {
    const expected = execFileSync("openssl", ["passwd", "-6", "-salt", "vegetable", "-stdin"], {
      input: password,
    })
      .toString()
      .trim();
    expect(await passwordHash(password, "vegetable")).toBe(expected);
  }
}, 30000);
