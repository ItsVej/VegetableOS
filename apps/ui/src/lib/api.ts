import type { components, paths } from "./api.gen";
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
export async function request(method: "GET" | "POST", path: string, body?: unknown): Promise<unknown> {
  const response = await fetch(path, {
    method,
    credentials: "same-origin",
    cache: "no-store",
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  if (!response.ok) {
    // Approval and workspace conflicts expose closed owner-safe messages. 5xx/52x bodies may come
    // from Cloudflare (a slow start can exceed its ~100 s limit), so they are never shown.
    const lifecycle = /^\/owner\/nodes\/[^/]+\/workspaces\/[^/]+\/(?:start|stop)$/.test(path);
    // Node refusals for these owner actions are short plain text; React renders them escaped.
    // 401/403/429 may be Cloudflare Access pages, so only hub (400) and node (409) refusals qualify.
    const explained =
      [400, 409].includes(response.status) &&
      (path === "/owner/updates" ||
        path === "/owner/updates/packages" ||
        /^\/owner\/nodes\/[^/]+\/(?:workspaces|t3-connect|return)$/.test(path) ||
        /^\/owner\/nodes\/[^/]+\/workspaces\/[^/]+\/(?:checkpoint|restore)$/.test(path));
    const message =
      method === "POST" &&
      (explained ||
        (response.status === 409 && path === "/owner/approvals") ||
        (path === "/owner/instructions" && response.status >= 400 && response.status < 500) ||
        (path === "/owner/passkey" && [400, 409].includes(response.status)) ||
        (lifecycle && [404, 409].includes(response.status)) ||
        (/^\/owner\/nodes\/[^/]+\/workspace-delete$/.test(path) &&
          response.status >= 400 &&
          response.status < 500))
        ? (await response.text()).slice(0, 500)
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
