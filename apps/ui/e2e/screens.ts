// Every main screen and the states worth looking at. One list, so the screenshots, the axe run
// and any audit all walk the same garden.
import type { Page } from "@playwright/test";
import type { Scenario } from "./garden.ts";
import { HUB, print, SECOND, THIRD } from "./garden.ts";

const shop = `/workspaces/${HUB}/shop`;
const stopped = `/workspaces/${HUB}/atlas-api`;
const frosted = `/workspaces/${SECOND}/field-notes`;
const press = (name: RegExp) => (page: Page) => page.getByRole("button", { name }).first().click();

export const screens: [
  name: string,
  scenario: Scenario,
  path: string,
  then?: (page: Page) => Promise<unknown>,
][] = [
  ["workspaces", "normal", "/workspaces"],
  ["workspaces", "empty", "/workspaces"],
  ["workspaces", "attention", "/workspaces"],
  ["workspaces", "stale", "/workspaces"],
  ["workspaces", "many", "/workspaces"],
  ["new-workspace", "normal", "/workspaces", press(/^New workspace on/)],
  ["new-workspace", "empty", "/workspaces", press(/^New workspace on/)],
  ["workspace-setup", "normal", `${shop}/setup`],
  ["workspace-terminal", "normal", `${shop}/terminal`],
  ["workspace-desktop", "normal", `${shop}/desktop`],
  [
    "workspace-terminal-open",
    "normal",
    `${shop}/terminal`,
    async (page) => {
      await press(/^Connect terminal$/)(page);
      await page.getByRole("button", { name: /^Disconnect/ }).waitFor();
      // The terminal draws with WebGL, which a headless browser leaves blank: this screen shows
      // the connected state around it, not the text inside it.
      await page.waitForTimeout(600);
    },
  ],
  [
    "workspace-desktop-open",
    "normal",
    `${shop}/desktop`,
    async (page) => {
      await press(/^Connect desktop$/)(page);
      await page.getByRole("button", { name: /^Disconnect/ }).waitFor();
    },
  ],
  ["workspace-instructions", "normal", `${shop}/agent-context`],
  ["workspace-network", "normal", `${shop}/network`],
  ["workspace-settings", "normal", `${shop}/settings`],
  [
    "workspace-menu",
    "normal",
    `${shop}/setup`,
    (page) => page.locator(".workspace-actions [aria-haspopup]").first().click(),
  ],
  ["workspace-stopped", "normal", `${stopped}/setup`],
  ["workspace-stopped-terminal", "normal", `${stopped}/terminal`],
  ["workspace-frosted", "attention", `${frosted}/setup`],
  ["models", "normal", "/models"],
  ["models", "empty", "/models"],
  ["approvals", "normal", "/settings/approvals"],
  ["approvals", "attention", "/settings/approvals"],
  ["machines", "normal", "/machines"],
  ["machines", "attention", "/machines"],
  ["machines", "stale", "/machines"],
  ["machines", "many", "/machines"],
  ["updates", "attention", "/machines#updates"],
  ["updates", "no-releases", "/machines#updates"],
  ["updates", "updating", "/machines#updates"],
  ["updates", "update-failed", "/machines#updates"],
  ["updates", "update-rolled-back", "/machines#updates"],
  ["updates", "update-interrupted", "/machines#updates"],
  ["add-machine", "normal", "/machines", press(/^Add a machine$/)],
  ["add-machine", "empty", "/machines"],
  ["add-machine", "joining", "/machines"],
  ["add-machine", "joining-several", "/machines"],
  ["add-machine-link", "kept", `/machines#join=${print("3f9c")}`],
  [
    "add-machine-kind",
    "normal",
    "/machines",
    async (page) => {
      await press(/^Add a machine$/)(page);
      await page.getByText("A PC you keep using").click();
    },
  ],
  ["machine-sheet-kept-asleep", "kept", `/machines#machine-${THIRD}`],
  ["machine-sheet", "normal", `/machines#machine-${HUB}`],
  ["machine-sheet-frosted", "attention", `/machines#machine-${SECOND}`],
  ["machine-sheet-offline", "attention", `/machines#machine-${THIRD}`],
  ["instructions", "normal", "/settings/agent-defaults"],
  ["safety", "normal", "/settings/safety"],
  ["activity", "normal", "/settings/activity"],
  ["frost", "normal", "/workspaces", press(/^Frost everything/)],
  ["passkey-help", "normal", "/help/passkey-replacement"],
  ["sign-in", "signed-out", "/"],
  ["first-passkey", "unclaimed", "/"],
  ["unreachable", "unreachable", "/"],
  ["not-found", "normal", "/nodes"],
];
