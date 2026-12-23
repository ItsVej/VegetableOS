import { useQueryClient } from "@tanstack/react-query";
import { ago, useNow, when } from "@/lib/age";
import { hubStale, useHubLink } from "@/lib/hub-link";

/** Shown on every screen while the hub is not answering: what you see is old, and how old. */
export function HubLinkNotice() {
  const link = useHubLink();
  const client = useQueryClient();
  const now = useNow(5000);
  if (!hubStale(link)) return null;
  if (link.signedOut)
    return (
      <p role="status" data-testid="hub-link" className="connection-banner">
        <span>
          <strong>Your sign-in has expired.</strong>
        </span>
        {/* Loading the page again is what reaches the sign-in page; asking the hub again cannot. */}
        <button type="button" onClick={() => location.reload()}>
          Sign in again
        </button>
      </p>
    );
  return (
    <p role="status" data-testid="hub-link" className="connection-banner">
      <span>
        <strong>Can’t reach your garden.</strong>
        {link.answeredAt > 0 &&
          ` What you see is from ${when(link.answeredAt, now)}, ${ago(link.answeredAt, now)}.`}
        {/* A moment's silence passes by itself. After two minutes the owner can do something. */}
        {link.answeredAt > 0 &&
          now - link.answeredAt > 120_000 &&
          " Check this device’s connection, then your hub’s power and network cable."}
      </span>
      <button type="button" onClick={() => void client.refetchQueries({ type: "active" })}>
        Try again
      </button>
    </p>
  );
}
