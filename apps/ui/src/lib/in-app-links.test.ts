import { inAppHref } from "./in-app-links";

function click(html: string, init: MouseEventInit = {}) {
  document.body.innerHTML = html;
  let result: string | undefined = "not dispatched";
  const listener = (event: MouseEvent) => {
    result = inAppHref(event);
    event.preventDefault();
  };
  document.addEventListener("click", listener);
  document
    .querySelector("[data-click]")
    ?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, ...init }));
  document.removeEventListener("click", listener);
  return result;
}

it("routes a same-origin link, keeping its search and hash", () => {
  expect(click('<a data-click href="/settings/machines?x=1#machine-a">Machine</a>')).toBe(
    "/settings/machines?x=1#machine-a",
  );
});
it("routes a click on something inside the link", () => {
  expect(click('<a href="/workspaces"><span data-click>Workspaces</span></a>')).toBe("/workspaces");
});
it.each([
  ["another site", '<a data-click href="https://example.invalid/docs">Docs</a>', {}],
  ["a new tab", '<a data-click href="/workspaces" target="_blank">Open</a>', {}],
  ["a download", '<a data-click href="/recovery.json" download>Save</a>', {}],
  ["a target on this page", '<a data-click href="#main-content">Skip</a>', {}],
  ["the owner API", '<a data-click href="/owner/openapi.json">API</a>', {}],
  ["a data link", '<a data-click href="data:application/json,{}">Save</a>', {}],
  ["a modified click", '<a data-click href="/workspaces">Open</a>', { ctrlKey: true }],
  ["a middle click", '<a data-click href="/workspaces">Open</a>', { button: 1 }],
  ["something that is not a link", "<button data-click>Go</button>", {}],
])("leaves %s to the browser", (_name, html, init) => {
  expect(click(html, init)).toBeUndefined();
});
it("leaves a click another handler already took", () => {
  document.body.innerHTML = '<a data-click href="/workspaces">Open</a>';
  const event = new MouseEvent("click", { bubbles: true, cancelable: true });
  document.querySelector("a")?.addEventListener("click", (e) => e.preventDefault());
  let result: string | undefined = "unset";
  const listener = (e: MouseEvent) => {
    result = inAppHref(e);
  };
  document.addEventListener("click", listener);
  document.querySelector("a")?.dispatchEvent(event);
  document.removeEventListener("click", listener);
  expect(result).toBeUndefined();
});
