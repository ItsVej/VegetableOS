import { UpdateBadge } from "./updates";
export function SettingsNavigation({ area }: { area: string }) {
  return (
    <nav className="settings-links" aria-label="Settings sections">
      {[
        ["approvals", "Approvals"],
        ["machines", "Machines"],
        ["agents", "Agent defaults"],
        ["safety", "Safety & account"],
      ].map(([id, label]) => (
        <a
          key={id}
          href={id === "agents" ? "/settings/agent-defaults" : `/settings/${id}`}
          aria-current={area === id ? "page" : undefined}
        >
          {label}
          {id === "machines" && <UpdateBadge />}
        </a>
      ))}
    </nav>
  );
}
