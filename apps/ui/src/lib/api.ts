import type { components, paths } from "./api.gen";
import { hubAnswered, hubSignedOut, hubSilent } from "./hub-link";
export type Operation = components["schemas"]["Operation"];
export type ApprovalRequest = components["schemas"]["Approval"];
export type Pending = components["schemas"]["Pending"];
export type Queue = components["schemas"]["Queue"];
export type Assertion = components["schemas"]["Assertion"];
// Session authentication is supplied by the owner reverse proxy (P4T6). No secrets in browser storage.
type GetPath = { [P in keyof paths]: paths[P] extends { get: unknown } ? P : never }[keyof paths];
type PostPath = { [P in keyof paths]: paths[P] extends { post: unknown } ? P : never }[keyof paths];
export class ApiError extends Error {
  constructor(
    public status: number,
    message?: string,
  ) {
    super(message || `Hub error ${status}`);
  }
}
/** The hub gave no answer: the request failed, timed out, or a proxy answered in its place. */
export class HubUnreachable extends Error {
  constructor(public reason: "timeout" | "network" | "signed-out") {
    super(
      reason === "timeout"
        ? "The hub did not answer in time"
        : reason === "signed-out"
          ? "Your sign-in has expired"
          : "The hub could not be reached",
    );
  }
}
/**
 * Seconds after which a wait on a settled workspace is given up as lost. The hub lets a new
 * request take such a wait's place from the same moment: `LOST_AFTER` in
 * crates/veg-hub/src/api/lifecycle.rs is this number, and a test holds the two together.
 */
export const LOST_AFTER = 360;
// Reads are quick or broken. A write may wait for a machine, which the hub allows 15 minutes.
const TIMEOUT_MS = { GET: 20_000, POST: 930_000 };
// Starts and stops are followed in the hub's own list, so their answer is not waited for longer
// than that list trusts a machine that went silent.
const LIFECYCLE = /^\/owner\/nodes\/[^/]+\/workspaces\/[^/]+\/(?:start|stop)(?:\?|$)/;
const timeout = (method: "GET" | "POST", path: string) =>
  LIFECYCLE.test(path) ? LOST_AFTER * 1000 : TIMEOUT_MS[method];
/**
 * Whether a response shows the hub is serving. A 5xx to a read is not service, with one
 * exception: on a machine's own path the hub may be reporting that it cannot reach that machine,
 * which says nothing either way unless a proxy wrote the page. A 5xx to a write says nothing
 * either: a proxy gives up on a slow start long before the hub does, and the next read will tell.
 */
function heard(method: string, path: string, response: Response): boolean | undefined {
  if (response.status < 500) return true;
  if (method !== "GET") return undefined;
  const proxy =
    response.status >= 520 || (response.headers?.get("content-type") ?? "").startsWith("text/html");
  return !proxy && MACHINE_PATH.test(path) ? undefined : false;
}
const MACHINE_PATH = /^\/owner\/nodes\/[^/]+\//;
/**
 * Paths whose answer waits on a machine: its own, and the update list, which asks every machine.
 * The hub holds such a request open while a machine that has just gone quiet says nothing, so
 * running out of time there is that machine's silence and not the hub's.
 */
const waitsOnMachine = (path: string) => MACHINE_PATH.test(path) || path === "/owner/updates";
export async function request(method: "GET" | "POST", path: string, body?: unknown): Promise<unknown> {
  // A timer rather than AbortSignal.timeout, so the request ends even when the hub accepts the
  // connection and then says nothing.
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeout(method, path));
  let response: Response;
  const send = () =>
    fetch(path, {
      method,
      credentials: "same-origin",
      cache: "no-store",
      // The hub never redirects. The access service in front of it does, to its sign-in page, once
      // its session has ended; following that would only fail without saying why.
      redirect: "manual",
      signal: abort.signal,
      headers: body === undefined ? {} : { "Content-Type": "application/json" },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
  try {
    response = await send().catch((error) => {
      // A phone that moves from Wi-Fi to mobile data cuts off what it was reading. Ask once more.
      if (method !== "GET" || abort.signal.aborted) throw error;
      return send();
    });
  } catch {
    if (!(abort.signal.aborted && waitsOnMachine(path))) hubSilent();
    throw new HubUnreachable(abort.signal.aborted ? "timeout" : "network");
  } finally {
    clearTimeout(timer);
  }
  if (response.type === "opaqueredirect") {
    hubSignedOut();
    throw new HubUnreachable("signed-out");
  }
  const serving = heard(method, path, response);
  if (serving) hubAnswered();
  else if (serving === false) hubSilent();
  if (!response.ok) {
    // Approval and workspace conflicts expose closed owner-safe messages. 5xx/52x bodies may come
    // from Cloudflare (a slow start can exceed its ~100 s limit), so they are never shown.
    // Node refusals for these owner actions are short plain text; React renders them escaped.
    // 401/403/429 may be Cloudflare Access pages, so only hub (400) and node (409) refusals qualify.
    const explained =
      [400, 409].includes(response.status) &&
      (path === "/owner/updates" ||
        path === "/owner/updates/packages" ||
        /^\/owner\/nodes\/[^/]+\/(?:workspaces|t3-connect|return)$/.test(path) ||
        /^\/owner\/nodes\/[^/]+\/workspaces\/[^/]+\/(?:checkpoint|restore)$/.test(path));
    // A frost that did not reach every machine answers 503 with what each one said. Only that
    // list is read; a proxy's page in its place is not.
    const frost =
      path === "/owner/panic" &&
      response.status === 503 &&
      !(response.headers?.get("content-type") ?? "").startsWith("text/html");
    const message =
      method === "POST" &&
      (explained ||
        frost ||
        (response.status === 409 && path === "/owner/approvals") ||
        (path === "/owner/instructions" && response.status >= 400 && response.status < 500) ||
        (path === "/owner/passkey" && [400, 409].includes(response.status)) ||
        (LIFECYCLE.test(path) && [404, 409].includes(response.status)) ||
        (/^\/owner\/nodes\/[^/]+\/workspace-delete$/.test(path) &&
          response.status >= 400 &&
          response.status < 500))
        ? (await response.text()).slice(0, frost ? 20_000 : 500)
        : undefined;
    throw new ApiError(
      response.status,
      message ??
        (method === "POST" && path === "/owner/approvals"
          ? "The machine did not confirm the result. Check its state before creating another request."
          : undefined),
    );
  }
  return response.json();
}
export const api = {
  get: (path: GetPath, node?: string) =>
    request("GET", path.replace("{node}", encodeURIComponent(node ?? ""))),
  post: (path: PostPath, node?: string, name?: string, body?: unknown) =>
    request(
      "POST",
      path
        .replace("{node}", encodeURIComponent(node ?? ""))
        .replace("{name}", encodeURIComponent(name ?? ""))
        .replace("{task}", encodeURIComponent(name ?? "")),
      body,
    ),
  queue: () => request("GET", "/owner/approvals") as Promise<Queue>,
  approve: (body: ApprovalRequest) => request("POST", "/owner/approvals", body),
  dismissApproval: (id: string) => request("POST", "/owner/approvals/dismiss", { id }),
};
