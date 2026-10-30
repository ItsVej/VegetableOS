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
    for (const channel of [undefined, "chromium"]) {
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
      const browser = await chromium.launch({ headless: true, channel, args });
      try {
        const page = await browser.newPage();
        await page.goto(pathToFileURL(file).href);
        assert.equal(await page.locator("h1").textContent(), "VegetableOS offline browser");
        const screenshot = path.join(directory, "page.png");
        await page.screenshot({ path: screenshot });
        assert(fs.statSync(screenshot).size > 100);
        assert.equal(fs.readFileSync(screenshot).subarray(1, 4).toString(), "PNG");
        console.log(
          `TEMPLATE-BROWSER-RENDER PASS: ${channel || "headless-shell"} local DOM and PNG ${fs.statSync(screenshot).size} bytes`,
        );
        const processInfo = await verifySandbox(browser);
        const inspection = process.argv.find((arg) => arg.startsWith("--inspection-dir="));
        if (inspection) {
          const directory = inspection.slice("--inspection-dir=".length);
          const ready = path.join(directory, "ready.json");
          const checked = path.join(directory, "checked");
          fs.writeFileSync(
            ready + ".partial",
            JSON.stringify({ engine: channel || "headless-shell", processInfo }),
          );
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
