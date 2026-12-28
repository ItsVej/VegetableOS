import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import test from "node:test";
import { dump, load } from "js-yaml";
import { fleetGuard, violations } from "./workflow-policy.mjs";

const review = readFileSync("fixtures/workflows/review.yml", "utf8");

test("IT workflow-escalation: every committed workflow obeys policy", () => {
  for (const name of readdirSync(".github/workflows").filter((n) => /\.ya?ml$/.test(n))) {
    assert.deepEqual(violations(readFileSync(`.github/workflows/${name}`, "utf8"), name), [], name);
  }
});

// Parsed negative fixtures exercise each rule independently of YAML spelling/indentation.
const fixtures = [
  [
    "permissions",
    (w) => {
      w.jobs.review.permissions.contents = "write";
    },
  ],
  [
    "permissions",
    (w) => {
      w.permissions = "write-all";
    },
  ],
  [
    "permissions",
    (w) => {
      delete w.jobs.review.permissions;
    },
  ],
  [
    "permissions",
    (w) => {
      w.jobs.review.permissions.issues = "write";
    },
  ],
  [
    "pull_request_target",
    (w) => {
      w.on = "pull_request_target";
    },
  ],
  [
    "workflow_run-write",
    (w) => {
      w.on = { workflow_run: { workflows: ["ci"], types: ["completed"] } };
    },
  ],
  [
    "id-token",
    (w) => {
      w.jobs.review.permissions["id-token"] = "write";
    },
  ],
  [
    "persist-credentials",
    (w) => {
      w.jobs.review.steps[0].with["persist-credentials"] = true;
    },
  ],
  [
    "persist-credentials",
    (w) => {
      delete w.jobs.review.steps[0].with;
    },
  ],
  [
    "action-pin",
    (w) => {
      w.jobs.review.steps[0].uses = "actions/checkout@v7";
    },
  ],
  [
    "action-pin",
    (w) => {
      w.jobs.review.steps.push({ uses: "vendor/action@main" });
    },
  ],
  [
    "schedule",
    (w) => {
      w.on = { schedule: [{ cron: "0 0 * * *" }] };
    },
  ],
  [
    "push",
    (w) => {
      w.on = "push";
    },
  ],
  [
    "push",
    (w) => {
      w.on = { push: { branches: ["agent/**"] } };
    },
  ],
  [
    "push",
    (w) => {
      w.on = { push: { tags: ["*"] } };
    },
  ],
  [
    "push",
    (w) => {
      w.on = { push: { "branches-ignore": ["master"] } };
    },
  ],
  [
    "fleet-guard",
    (w) => {
      delete w.jobs.review.if;
    },
  ],
  [
    "fleet-guard",
    (w) => {
      w.jobs.review.if = `${fleetGuard} || true`;
    },
  ],
  [
    "fleet-guard",
    (w) => {
      w.jobs.review.if = "github.event.repository.private == true";
    },
  ],
  [
    "fleet-guard",
    (w) => {
      w.jobs.review["runs-on"] = ["self-hosted", "linux"];
      delete w.jobs.review.if;
    },
  ],
  [
    "runner",
    (w) => {
      // biome-ignore lint/suspicious/noTemplateCurlyInString: literal GitHub expression fixture
      w.jobs.review["runs-on"] = "${{ inputs.runner }}";
    },
  ],
  [
    "permissions",
    (w) => {
      w.jobs.other = structuredClone(w.jobs.review);
    },
  ],
];
for (const [index, [rule, mutate]] of fixtures.entries()) {
  test(`negative fixture ${index}: ${rule}`, () => {
    const workflow = load(review);
    mutate(workflow);
    assert.ok(violations(dump(workflow), "review.yml").includes(rule), rule);
  });
}
test("duplicate YAML keys fail closed", () => {
  assert.throws(() => violations(`${review}\npermissions: write-all\n`, "review.yml"));
});

test("build dispatch cannot select an unprotected branch", () => {
  const image = load(readFileSync(".github/workflows/image.yml", "utf8"));
  delete image.jobs.image.if;
  assert.ok(violations(dump(image), "image.yml").includes("build-ref"));
});

test("protected push filters and read-only workflow_run are accepted", () => {
  const workflow = load(readFileSync(".github/workflows/ci.yml", "utf8"));
  workflow.on = { push: { branches: ["master"], tags: ["v*"] } };
  assert.deepEqual(violations(dump(workflow), "ci.yml"), []);
  workflow.on = { workflow_run: { workflows: ["ci"], types: ["completed"] } };
  assert.deepEqual(violations(dump(workflow), "ci.yml"), []);
});

test("image publication allows packages write only on guarded image jobs", () => {
  const image = load(readFileSync(".github/workflows/image.yml", "utf8"));
  assert.deepEqual(violations(dump(image), "image.yml"), []);
  for (const event of [
    { pull_request: {} },
    { push: { branches: ["master"] } },
    { push: { tags: ["v*"] } },
    { push: {} },
  ]) {
    const fixture = structuredClone(image);
    fixture.on = event;
    assert.ok(violations(dump(fixture), "image.yml").includes("permissions"));
  }
  image.jobs.other = structuredClone(image.jobs.image);
  assert.ok(violations(dump(image), "image.yml").includes("permissions"));
  const fixture = load(review);
  fixture.jobs.review.permissions.packages = "write";
  assert.ok(violations(dump(fixture), "review.yml").includes("permissions"));
});

for (const [key, context] of [
  ["env", "runner"],
  ["env", "env"],
  ["env", "steps"],
  ["name", "secrets"],
  ["concurrency", "runner"],
  ["if", "matrix"],
]) {
  test(`job ${key} refuses ${context} context`, () => {
    const workflow = load(review);
    const expression = "${{ " + context + ".temp }}";
    workflow.jobs.review[key] = key === "env" ? { BAD: expression } : expression;
    assert.ok(violations(dump(workflow), "review.yml").includes("job-context"));
  });
}
test("review tool config and exact askpass host", () => {
  assert.match(review, /permission: \{"\*": "deny", read: "allow", glob: "allow", grep: "allow"/);
  for (const tool of ["edit", "bash", "webfetch"]) assert.ok(review.includes(`${tool}: "deny"`));
  assert.ok(!review.includes("*github.com*"));
  assert.ok(review.includes("https://x-access-token@github.com"));
});

test("bare job if refuses runner context", () => {
  const workflow = load(review);
  workflow.jobs.review.if = "runner.os == 'Linux'";
  assert.ok(violations(dump(workflow), "review.yml").includes("job-context"));
});

test("context objects cannot bypass job scope with toJSON", () => {
  const workflow = load(review);
  workflow.jobs.review.env.BAD = "${{ toJSON(runner) }}";
  assert.ok(violations(dump(workflow), "review.yml").includes("job-context"));
});

test("release workflows require 40-char commit SHA pins for every action", () => {
  const workflow = load(readFileSync(".github/workflows/release.yml", "utf8"));
  assert.deepEqual(violations(dump(workflow), "release.yml"), []);
  for (const action of [
    "actions/checkout@v7.0.1",
    "actions/upload-artifact@main",
    "third-party/upload-artifact@v7.0.2",
  ]) {
    const fixture = structuredClone(workflow);
    fixture.jobs.release.steps[0].uses = action;
    assert.ok(violations(dump(fixture), "release.yml").includes("action-pin"), action);
  }
});

test("release accepts only v-tag hosted builds with image->release separation", () => {
  const release = load(readFileSync(".github/workflows/release.yml", "utf8"));
  assert.deepEqual(violations(dump(release), "release.yml"), []);
  for (const mutate of [
    (w) => {
      w.on.workflow_dispatch = null;
    },
    (w) => {
      w.on = { push: { branches: ["master"] } };
    },
    (w) => {
      w.jobs.release["runs-on"] = "vegetableos-ci";
    },
    (w) => {
      w.jobs.release["runs-on"] = ["self-hosted", "linux"];
    },
    (w) => {
      delete w.jobs.release.needs;
    },
    (w) => {
      delete w.jobs.release.environment;
    },
    (w) => {
      w.jobs.release.environment = "production";
    },
    (w) => {
      w.jobs.release.environment = { name: "release" };
    },
    (w) => {
      // biome-ignore lint/suspicious/noTemplateCurlyInString: literal GitHub expression fixture
      w.jobs.release.environment = "${{ inputs.env }}";
    },
    (w) => {
      w.jobs.image.environment = "release";
    },
    (w) => {
      w.jobs.image.permissions.contents = "write";
    },
    (w) => {
      w.jobs.release.permissions.contents = "read";
    },
    (w) => {
      w.jobs.release.permissions.packages = "write";
    },
    (w) => {
      w.permissions.contents = "write";
    },
  ]) {
    const w = structuredClone(release);
    mutate(w);
    assert.ok(violations(dump(w), "release.yml").length > 0);
  }
});

test("only release.yml may attach to the release environment", () => {
  for (const [file, job] of [
    ["ci.yml", "check"],
    ["image.yml", "image"],
  ]) {
    const workflow = load(readFileSync(`.github/workflows/${file}`, "utf8"));
    workflow.jobs[job].environment = "release";
    assert.ok(violations(dump(workflow), file).includes("environment"), file);
  }
  const rev = load(review);
  rev.jobs.review.environment = "release";
  assert.ok(violations(dump(rev), "review.yml").includes("environment"));
});
