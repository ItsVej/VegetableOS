// Runs as ubuntu with no NIC. The identical namespace assertion is used for red.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { createRequire } = require("node:module");
const { pathToFileURL } = require("node:url");
const local = process.argv.includes("--project-local");
const resolved = require.resolve("playwright");
const core = createRequire(resolved).resolve("playwright-core");
if (local) {
  for (const file of [resolved, core])
    assert(file.startsWith(path.join(__dirname, "node_modules") + "/"), file);
} else {
  assert(resolved.startsWith("/usr/local/lib/node_modules/playwright/"), resolved);
  assert(core.startsWith("/usr/local/lib/node_modules/playwright-core/"), core);
}
const { chromium } = require(resolved);
console.log(`TEMPLATE-BROWSER-PACKAGE PASS: ${local ? "project-local" : "global"} ${resolved} core=${core}`);

async function verifySandbox(browser) {
  const session = await browser.newBrowserCDPSession();
  const { processInfo } = await session.send("SystemInfo.getProcessInfo");
  const renderers = processInfo.filter((p) => p.type === "renderer");
  assert(renderers.length > 0, "no renderer to inspect");
  const own = fs
    .readFileSync("/proc/self/status", "utf8")
    .match(/^NSpid:\s+(.+)$/m)[1]
    .trim()
    .split(/\s+/);
  for (const { id } of renderers) {
    const status = fs.readFileSync(`/proc/${id}/status`, "utf8");
    const pids = status
      .match(/^NSpid:\s+(.+)$/m)[1]
      .trim()
      .split(/\s+/);
    assert(pids.length > own.length, `SANDBOX ASSERTION FAILED: renderer ${id} NSpid=${pids} caller=${own}`);
    const userMap = fs.readFileSync(`/proc/${id}/uid_map`, "utf8").trim();
    assert.notEqual(
      userMap,
      fs.readFileSync("/proc/self/uid_map", "utf8").trim(),
      "renderer user namespace missing",
    );
    assert.equal(status.match(/^Seccomp:\s+(\d+)$/m)[1], "2", "renderer seccomp filter missing");
    console.log(
      `TEMPLATE-BROWSER-SANDBOX PASS: renderer=${id} NSpid=${pids} caller=${own} Seccomp=2 uid_map=${userMap.replaceAll(/\s+/g, ":")}`,
    );
  }
  return processInfo;
}

(async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "browser-smoke-"));
  try {
    const file = path.join(directory, "index.html");
    fs.writeFileSync(file, "<!doctype html><title>Offline</title><h1>VegetableOS offline browser</h1>");
    for (const channel of [undefined, "chromium", "chrome"]) {
      // Unmodified Playwright defaults include --no-sandbox. The second launch
      // also challenges every disabling switch (including their =value forms).
      const args = process.argv.includes("--disable-sandboxes")
        ? [
            "--no-sandbox=true",
            "--disable-namespace-sandbox",
            "--disable-seccomp-filter-sandbox=true",
            "--disable-setuid-sandbox",
            "--disable-gpu-sandbox",
            "--single-process",
            "--in-process-gpu",
            "--no-zygote",
          ]
        : [];
      if (process.argv.includes("--disable-sandboxes")) {
        args.push(...args.map((arg) => arg.slice(1)));
      }
      const browser =
        channel || args.length ? await chromium.launch({ channel, args }) : await chromium.launch();
      try {
        const page = await browser.newPage();
        if (!channel && !process.argv.includes("--disable-sandboxes")) {
          await page.goto("brave://policy");
          const policies = await page.evaluate(async () => {
            const { addWebUiListener } = await import("chrome://resources/js/cr.js");
            return await new Promise((resolve, reject) => {
              const timer = setTimeout(() => reject(new Error("policy event timeout")), 5000);
              addWebUiListener("policies-updated", (_names, values) => {
                clearTimeout(timer);
                resolve(values.policyGroups.chrome.policies);
              });
              chrome.send("listenPoliciesUpdates");
              chrome.send("reloadPolicies");
            });
          });
          const expected = JSON.parse(
            fs.readFileSync("/etc/brave/policies/managed/vegetableos.json", "utf8"),
          );
          for (const [key, value] of Object.entries(expected)) {
            assert(policies[key], `unrecognized policy ${key}`);
            assert.deepEqual(policies[key].value, value, JSON.stringify(policies[key]));
            assert(!policies[key].error, JSON.stringify(policies[key]));
            assert.equal(policies[key].source, "platform", `${key} ${JSON.stringify(policies[key])}`);
            // Chromium 158 reports the level as its enum (POLICY_LEVEL_MANDATORY = 1).
            assert(
              policies[key].level === "mandatory" || policies[key].level === 1,
              `${key} ${JSON.stringify(policies[key])}`,
            );
          }
          console.log(
            `TEMPLATE-BRAVE-POLICIES-LOADED PASS: ${Object.keys(expected).length} mandatory platform policies`,
          );
        }
        await page.goto(pathToFileURL(file).href);
        assert.equal(await page.locator("h1").textContent(), "VegetableOS offline browser");
        const screenshot = path.join(directory, "page.png");
        await page.screenshot({ path: screenshot });
        assert(fs.statSync(screenshot).size > 100);
        assert.equal(fs.readFileSync(screenshot).subarray(1, 4).toString(), "PNG");
        console.log(
          `TEMPLATE-BROWSER-RENDER PASS: ${channel || "default"} local DOM and PNG ${fs.statSync(screenshot).size} bytes`,
        );
        assert(["158.0.8127.42", "158.1.100.58"].includes(browser.version()), browser.version());
        const processInfo = await verifySandbox(browser);
        const inspection = process.argv.find((arg) => arg.startsWith("--inspection-dir="));
        if (inspection) {
          const directory = inspection.slice("--inspection-dir=".length);
          const ready = path.join(directory, "ready.json");
          const checked = path.join(directory, "checked");
          fs.writeFileSync(ready + ".partial", JSON.stringify({ engine: channel || "default", processInfo }));
          fs.renameSync(ready + ".partial", ready);
          const deadline = Date.now() + 30000;
          while (!fs.existsSync(checked)) {
            assert(Date.now() < deadline, "root browser inspection timed out");
            await new Promise((resolve) => setTimeout(resolve, 20));
          }
          fs.unlinkSync(checked);
        }
      } finally {
        await browser.close();
      }
    }
  } finally {
    fs.rmSync(directory, { recursive: true, force: true });
  }
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
