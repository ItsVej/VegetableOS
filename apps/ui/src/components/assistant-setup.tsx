import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";

import type { paths } from "@/lib/api.gen";
type Status =
  paths["/owner/nodes/{node}/assistant-setup"]["get"]["responses"][200]["content"]["application/json"];
export function AssistantSetupAction() {
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const query = useQuery({
    queryKey: ["assistant-setup"],
    queryFn: async () => {
      const nodes = (await request("GET", "/owner/nodes")) as { node: string }[];
      const states = await Promise.allSettled(
        nodes.map(async ({ node }) => ({
          node,
          status: (await request(
            "GET",
            `/owner/nodes/${encodeURIComponent(node)}/assistant-setup`,
          )) as Status,
        })),
      );
      return states
        .flatMap((result) => (result.status === "fulfilled" ? [result.value] : []))
        .find(({ status }) => status.role === "hub");
    },
    retry: false,
    refetchInterval: 5000,
  });
  const data = query.data;
  return (
    <section aria-label="Assistant setup">
      <p role="status">
        {data
          ? `${data.status.state}: ${data.status.reason}`
          : "Assistant setup status unavailable. Check again."}
      </p>
      {data && data.status.state !== "ready" && (
        <button
          type="button"
          disabled={busy || (data.status.state === "setting up" && !data.status.repair_allowed)}
          onClick={async () => {
            setBusy(true);
            setMessage("");
            try {
              await request("POST", `/owner/nodes/${encodeURIComponent(data.node)}/assistant-setup`);
              setMessage(
                "Ready for your approval. Review the installation in Approvals and use your passkey.",
              );
            } catch {
              setMessage(
                "Setup could not be prepared. Check ChatGPT, the hub template and the operator fleet identity, then try again.",
              );
            } finally {
              setBusy(false);
            }
          }}
        >
          {busy ? "Preparing…" : "Set up the Assistant"}
        </button>
      )}
      {message && (
        <p role="status">
          {message} <a href="/approvals">Approvals</a>
        </p>
      )}
      {data?.status.state === "ready" && <a href="/assistant/">Open Assistant</a>}
      <button type="button" onClick={() => void query.refetch()}>
        Check again
      </button>
    </section>
  );
}
