import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { api } from "@/lib/api";
import { UpdateBadge } from "./updates";
export function SettingsNavigation({ area }: { area: string }) {
  const navigation = useRef<HTMLElement>(null);
  useEffect(() => {
    const nav = navigation.current;
    const active = nav?.querySelector<HTMLElement>(`[data-section="${area}"]`);
    if (nav && active) nav.scrollLeft = active.offsetLeft - nav.offsetLeft;
  }, [area]);
  return (
    <nav ref={navigation} className="settings-links" aria-label="Settings sections">
      {[
        ["approvals", "Approvals"],
        ["machines", "Machines"],
        // Short enough for all four to fit a phone; each page's title says it in full.
        ["agents", "Instructions"],
        ["safety", "Safety"],
      ].map(([id, label]) => (
        <a
          key={id}
          data-section={id}
          href={id === "agents" ? "/settings/agent-defaults" : `/settings/${id}`}
          aria-current={area === id ? "page" : undefined}
        >
          {label}
          {id === "machines" && <UpdateBadge />}
          {id === "approvals" && <ApprovalCount />}
        </a>
      ))}
    </nav>
  );
}

/** Pending approvals, read from the shell's queue query without fetching on its own. */
function ApprovalCount() {
  const queue = useQuery({ queryKey: ["approvals"], queryFn: api.queue, enabled: false });
  const count = Array.isArray(queue.data) ? queue.data.length : 0;
  return count > 0 ? (
    <span role="img" className="nav-badge" aria-label={`${count} pending`}>
      {count}
    </span>
  ) : null;
}
