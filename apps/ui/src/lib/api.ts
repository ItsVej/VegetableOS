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
  constructor(public status: number) {
    super(`Hub error ${status}`);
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
  if (!response.ok) throw new ApiError(response.status);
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
};
