import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";

// Daily exports are delayed, untrusted observations, never an authorization source.
export function WorkspaceUsage({ node, workspace }: { node: string; workspace: string }) {
  const [open, setOpen] = useState(false);
  const query = useQuery({
    queryKey: ["ledger-export"],
    queryFn: () => request("GET", "/owner/ledgers"),
    enabled: open,
    retry: false,
  });
  let requests = 0;
  let unknownTokens = 0;
  let tokens = 0n;
  let incomplete = false;
  if (Array.isArray(query.data)) {
    for (const day of query.data) {
      if (day?.node !== node) continue;
      if (typeof day.jsonl !== "string") {
        incomplete = true;
        continue;
      }
      for (const line of day.jsonl.split("\n").filter(Boolean)) {
        try {
          const event = JSON.parse(line);
          if (event.kind === "usage" && event.payload?.workspace === workspace) {
            requests++;
            if (Number.isSafeInteger(event.payload.tokens) && event.payload.tokens >= 0)
              tokens += BigInt(event.payload.tokens);
            else unknownTokens++;
          }
        } catch {
          incomplete = true;
        }
      }
    }
  }
  return (
    <details onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>Show model requests</summary>
      <p>
        Model requests in available daily machine records. Records may be delayed or incomplete and are not
        independently verified.
      </p>
      {query.isPending && <p role="status">Loading usage…</p>}
      {query.isError && <p role="alert">Usage unavailable. Try again when the hub returns.</p>}
      {query.isSuccess && (
        <>
          {(!Array.isArray(query.data) || incomplete) && <p role="status">Some records could not be read.</p>}
          {!requests ? (
            <p>No usage records available for this workspace. This does not confirm zero usage.</p>
          ) : (
            <dl>
              <div>
                <dt>Recorded requests</dt>
                <dd>{requests.toLocaleString()}</dd>
              </div>
              <div>
                <dt>Reported tokens</dt>
                <dd>{tokens.toLocaleString()}</dd>
              </div>
            </dl>
          )}
          {unknownTokens > 0 && (
            <p>
              {unknownTokens.toLocaleString()} {unknownTokens === 1 ? "request has" : "requests have"} no
              token count. Reported tokens exclude them.
            </p>
          )}
        </>
      )}
    </details>
  );
}
