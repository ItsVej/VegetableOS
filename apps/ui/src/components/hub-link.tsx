import { useQueryClient } from "@tanstack/react-query";
import { ago, useNow, when } from "@/lib/age";
import { hubStale, useHubLink } from "@/lib/hub-link";

/** Shown on every screen while the hub is not answering: what you see is old, and how old. */
export function HubLinkNotice() {
  const link = useHubLink();
  const client = useQueryClient();
  const now = useNow(5000);
  if (!hubStale(link)) return null;
  return (
    <p role="status" data-testid="hub-link" className="connection-banner">
      <span>
        <strong>Can’t reach your garden.</strong>
        {link.answeredAt > 0 &&
          ` What you see is from ${when(link.answeredAt, now)}, ${ago(link.answeredAt, now)}.`}
      </span>
      <button type="button" onClick={() => void client.refetchQueries({ type: "active" })}>
        Try again
      </button>
    </p>
  );
}
