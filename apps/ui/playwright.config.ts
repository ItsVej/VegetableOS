import { existsSync } from "node:fs";
import { defineConfig } from "@playwright/test";

// CANOPY_BASE_URL points the same suite at a real hub. Without it the fixture garden is started.
const external = process.env.CANOPY_BASE_URL;
const port = Number(process.env.CANOPY_FIXTURE_PORT ?? 4173);
// Drive the Chromium this machine already has; nothing is downloaded.
const executablePath =
  process.env.CANOPY_CHROMIUM ??
  ["/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/google-chrome"].find(existsSync);

export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  outputDir: process.env.CANOPY_EVIDENCE ? `${process.env.CANOPY_EVIDENCE}/playwright` : "test-results",
  fullyParallel: true,
  forbidOnly: true,
  workers: 4,
  reporter: [["list"]],
  timeout: 60_000,
  expect: { timeout: 10_000 },
  use: {
    baseURL: external ?? `http://localhost:${port}`,
    headless: true,
    launchOptions: executablePath ? { executablePath } : {},
    ...(process.env.CANOPY_STORAGE_STATE ? { storageState: process.env.CANOPY_STORAGE_STATE } : {}),
    // A bench hub with a private certificate is still worth looking at.
    ignoreHTTPSErrors: process.env.CANOPY_INSECURE_TLS === "1",
    // A trace records every request, with the owner session of a real hub in it.
    trace: external ? "off" : "retain-on-failure",
  },
  projects: [
    {
      name: "phone",
      use: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true },
    },
    { name: "desktop", use: { viewport: { width: 1440, height: 900 } } },
  ],
  ...(external
    ? {}
    : {
        webServer: {
          command: "node e2e/fixture-server.ts",
          url: `http://localhost:${port}/__fixture/ready`,
          reuseExistingServer: false,
          env: { CANOPY_FIXTURE_PORT: String(port) },
        },
      }),
});
