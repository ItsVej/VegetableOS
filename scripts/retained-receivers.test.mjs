import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
const read = (p) => readFileSync(p, "utf8");
test("receiver storage stays outside snapshots and destructive fixtures", () => {
  const storage = read("crates/veg-node/src/repository_storage.rs");
  assert(storage.includes('"veg-publisher-{ws}"'));
  assert(!/lvcreate|mkfs|lvremove/.test(storage));
  for (const file of ["workspace.sh", "restore.sh", "template.sh", "containment-1.sh", "pool.sh"]) {
    const source = read(`xtask/itest/${file}`);
    assert(source.indexOf("retained publisher storage") < source.indexOf("incus storage delete workspaces"));
  }
  assert(read("xtask/src/itest/drills/disk.sh").includes("retained publisher storage"));
  for (const file of ["snapshot.rs", "workspace_delete.rs"]) {
    assert(!/lvremove|vgremove|storage delete/.test(read(`crates/veg-node/src/${file}`)));
  }
});

test("root CLI deletion checks the name before workspace lookup", () => {
  const source = read("crates/veg-node/src/workspace.rs");
  assert(source.includes('"delete" => {\n            validate_name(project)?;\n            let exists'));
});
