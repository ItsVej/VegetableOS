// Every main screen and the states worth looking at. One list, so the screenshots, the axe run
// and any audit all walk the same garden.
import type { Page } from "@playwright/test";
import type { Scenario } from "./garden.ts";
import { HUB, SECOND, THIRD } from "./garden.ts";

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
  ["machines", "normal", "/settings/machines"],
  ["machines", "attention", "/settings/machines"],
  ["machines", "stale", "/settings/machines"],
  ["machines", "many", "/settings/machines"],
  ["machine-sheet", "normal", `/settings/machines#machine-${HUB}`],
  ["machine-sheet-frosted", "attention", `/settings/machines#machine-${SECOND}`],
  ["machine-sheet-offline", "attention", `/settings/machines#machine-${THIRD}`],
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
