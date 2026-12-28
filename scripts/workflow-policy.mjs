import { readFileSync } from "node:fs";
import { load } from "js-yaml";

const policy = JSON.parse(readFileSync(new URL("../policy/workflows.json", import.meta.url), "utf8"));

const workflows = policy.repositories["ItsVej/VegetableOS"];

export const fleetGuard = workflows["review.yml"].jobs.review.if;

// This is a deliberately small accepted workflow dialect, not an expression evaluator.
// Unknown runner expressions/reusable jobs fail closed; owner review must extend the policy.
export function violations(source, filename) {
  const errors = new Set();
  const fail = (rule) => errors.add(rule);
  const workflow = load(source);
  if (!workflow || typeof workflow !== "object") return ["workflow"];
  const contract = workflows[filename];
  if (!contract) fail("workflow-allowlist");
  const on = workflow.on;
  const events =
    typeof on === "string"
      ? { [on]: {} }
      : Array.isArray(on)
        ? Object.fromEntries(on.map((e) => [e, {}]))
        : on;
  if (!events || typeof events !== "object") fail("triggers");
  for (const [event, options] of Object.entries(events ?? {})) {
    if (!contract?.triggers.includes(event)) fail("triggers");
    if (contract?.push && event === "push" && JSON.stringify(options) !== JSON.stringify(contract.push))
      fail("push");
    if (event === "pull_request_target") fail("pull_request_target");
    if (event === "schedule") fail("schedule");
    if (
      ![
        "pull_request",
        "workflow_dispatch",
        "push",
        "workflow_run",
        "pull_request_target",
        "schedule",
      ].includes(event)
    )
      fail("triggers");
    if (event === "push") {
      const filters = options ?? {};
      if (
        (!filters.branches?.length && !filters.tags?.length) ||
        Object.keys(filters).some((k) => !["branches", "tags"].includes(k)) ||
        (filters.branches ?? []).some((b) => !policy.push_filters.branches.includes(b)) ||
        (filters.tags ?? []).some((t) => !policy.push_filters.tags.includes(t))
      )
        fail("push");
    }
  }
  function permissions(value, grants = policy.permissions) {
    if (!value || typeof value !== "object" || Array.isArray(value)) return fail("permissions");
    for (const [scope, access] of Object.entries(value)) {
      if (scope === "id-token") fail("id-token");
      if (grants[scope] !== access && access !== "none") fail("permissions");
      if (events?.workflow_run !== undefined && access === "write") fail("workflow_run-write");
    }
  }
  permissions(workflow.permissions);
  if (contract?.exact_events && JSON.stringify(events) !== JSON.stringify(contract.exact_events))
    fail("triggers");
  if (contract?.permissions && JSON.stringify(workflow.permissions) !== JSON.stringify(contract.permissions))
    fail("permissions");
  if (!workflow.jobs || !Object.keys(workflow.jobs).length) fail("jobs");
  for (const [id, job] of Object.entries(workflow.jobs ?? {})) {
    const allowed = contract?.jobs[id];
    if (!allowed) fail("permissions");
    for (const [key, value] of Object.entries(job)) {
      if (key === "steps") continue;
      const contexts = policy.job_contexts[key] ?? [];
      const text =
        key === "if" && !String(value).includes("${{") ? "${{ " + value + " }}" : JSON.stringify(value);
      const expressions = text.matchAll(/\$\{\{([\s\S]*?)\}\}/g);
      for (const [, expression] of expressions) {
        const unquoted = expression.replace(/'(?:[^']|'')*'/g, "");
        for (const match of unquoted.matchAll(/(?<![\w.-])([A-Za-z_][\w-]*)/g)) {
          const context = match[1];
          if (/^\s*\(/.test(unquoted.slice(match.index + context.length))) continue;
          if (!["true", "false", "null"].includes(context) && !contexts.includes(context))
            fail("job-context");
        }
      }
    }
    if (allowed?.if && job.if !== allowed.if) fail("build-ref");
    if (allowed?.needs && job.needs !== allowed.needs) fail("needs");
    if (allowed?.environment) {
      if (job.environment !== allowed.environment) fail("environment");
    } else if (job.environment !== undefined) {
      fail("environment");
    }
    for (const [scope, access] of Object.entries(job.permissions ?? {})) {
      if (access !== "none" && allowed?.permissions[scope] !== access) fail("permissions");
    }
    const review = filename === "review.yml" && id === "review";
    const image =
      filename === "image.yml" &&
      id === "image" &&
      JSON.stringify(events) === JSON.stringify({ workflow_dispatch: null }) &&
      job.if === "github.ref == 'refs/heads/master' || startsWith(github.ref, 'refs/tags/v')";
    const releaseImage =
      filename === "release.yml" &&
      id === "image" &&
      JSON.stringify(events) === JSON.stringify({ push: { tags: ["v*"] } }) &&
      job.environment === undefined;
    const release =
      filename === "release.yml" &&
      id === "release" &&
      JSON.stringify(events) === JSON.stringify({ push: { tags: ["v*"] } }) &&
      job.needs === "image" &&
      job.environment === "release";
    permissions(
      job.permissions,
      image || review || releaseImage || release || filename === "ci.yml" ? allowed?.permissions : {},
    );
    if (
      review &&
      (Object.keys(events ?? {}).join() !== "pull_request" ||
        JSON.stringify(job.permissions) !== JSON.stringify(allowed?.permissions))
    )
      fail("review");
    if (
      filename === "image.yml" &&
      (JSON.stringify(events) !== JSON.stringify({ workflow_dispatch: null }) ||
        job.if !== "github.ref == 'refs/heads/master' || startsWith(github.ref, 'refs/tags/v')")
    )
      fail("build-ref");
    if (allowed?.exact_permissions && JSON.stringify(job.permissions) !== JSON.stringify(allowed.permissions))
      fail("permissions");
    const runner = job["runs-on"];
    if (allowed?.runner && runner !== allowed.runner) fail("runner");
    if (runner !== "ubuntu-latest" && runner !== allowed?.runner) {
      if (runner !== "vegetableos-ci" && !(Array.isArray(runner) && runner.includes("self-hosted")))
        fail("runner");
      if (job.if !== fleetGuard || Object.keys(events ?? {}).join() !== "pull_request") fail("fleet-guard");
    }
    if (job.uses) fail("reusable-job");
    for (const step of job.steps ?? []) {
      if (
        step.uses &&
        !allowed?.versioned_actions?.includes(step.uses) &&
        !/^[\w.-]+\/[\w./-]+@[a-f0-9]{40}$/.test(step.uses)
      )
        fail("action-pin");
      if (step.uses?.startsWith("actions/checkout@") && step.with?.["persist-credentials"] !== false)
        fail("persist-credentials");
      if (step.with && "persist-credentials" in step.with && step.with["persist-credentials"] !== false)
        fail("persist-credentials");
    }
  }
  return [...errors];
}
