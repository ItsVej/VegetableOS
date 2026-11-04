import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Outlet, useRouterState } from "@tanstack/react-router";
import { type Ref, useEffect, useRef, useState } from "react";
import { api, request } from "@/lib/api";
import { saveCredentialId, signIn } from "@/lib/passkey";
import { Authentication } from "./authentication";
import { ConsoleRegistration } from "./console-registration";
import { Entry } from "./entry";
import { Panic } from "./panic";
import { Button } from "./ui/button";

export function Icon({ name = "machines" }: { name?: string }) {
  const paths: Record<string, string> = {
    today:
      "M12 3v2m0 14v2M3 12h2m14 0h2M5.6 5.6 7 7m10 10 1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0",
    approvals: "m12 3 8 3v6c0 5-8 9-8 9s-8-4-8-9V6z m-4 9 3 3 5-6",
    machines: "M12 21v-9M12 16C3 16 3 8 3 8s9-1 9 8Zm0-4c0-9 9-9 9-9s1 9-9 9Z",
    workspaces: "M3 4h7v6H3zM14 4h7v6h-7zM3 14h7v6H3zM14 14h7v6h-7z",
    assistant: "M21 11a8 8 0 0 1-8 8H5l-3 3V11a9 9 0 0 1 19 0Z",
    settings:
      "m9 3-1 3-3 1-2 3 2 2-1 3 3 3 3-1 2 2 3-2 1-3 3-1 1-4-3-2-1-3-4-1-2 2ZM16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0",
    alert: "M3 18 11 4c.5-1 1.5-1 2 0l8 14c.5 1 0 2-1 2H4c-1 0-1.5-1-1-2ZM12 9v4m0 3h.01",
    pause: "M8 5H5v14h3V5Zm11 0h-3v14h3V5Z",
    "arrow-right": "M4 12h16m-6-6 6 6-6 6",
    minus: "M5 12h14",
    check: "m5 12 4 4L20 5",
    drive: "M4 4h16v16H4zM4 14h16m-4 3h.01",
    close: "m6 6 12 12M6 18 18 6",
    plus: "M12 5v14M5 12h14",
    key: "M15 10a5 5 0 1 0 0 .1M15 10h7m-3 0v4m3-4v3",
  };
  return (
    <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
      <path d={paths[name] ?? paths.machines} />
    </svg>
  );
}
const areas = [
  ["/", "Today", "today"],
  ["/approvals", "Approvals", "approvals"],
  ["/machines", "Garden", "machines"],
  ["/workspaces", "Workspaces", "workspaces"],
  ["/assistant", "Assistant", "assistant"],
  ["/settings", "Settings", "settings"],
] as const;
export function FirstRun({ onSuccess }: { onSuccess: () => Promise<void> }) {
  return (
    <div className="auth-card">
      <div className="brand-mark">
        <Icon />
      </div>
      <Authentication
        welcome
        credentialId=""
        setCredentialId={(id) => {
          saveCredentialId(id);
        }}
        onSignedIn={() => {
          void onSuccess();
        }}
      />
    </div>
  );
}
export function SignIn({
  onSuccess,
  buttonRef,
  overlay = false,
}: {
  onSuccess: () => Promise<void>;
  buttonRef?: Ref<HTMLButtonElement>;
  overlay?: boolean;
}) {
  const [credentialId, setCredentialId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  return (
    <div className="auth-card">
      <div>
        <div className="brand-mark">
          <Icon />
        </div>
        <h1>{overlay ? "Welcome back" : "Sign in with your passkey"}</h1>
        <p>Canopy · your garden</p>
        <Button
          ref={buttonRef}
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            setError("");
            try {
              await signIn();
              await onSuccess();
            } catch {
              setError("Sign-in did not finish. Please try your passkey again.");
            } finally {
              setBusy(false);
            }
          }}
        >
          <Icon name="key" />
          {busy ? "Signing in…" : "Sign in with your passkey"}
        </Button>
        {error && <p role="alert">{error}</p>}
        <details>
          <summary>Set up without a code</summary>
          <ConsoleRegistration
            credentialId={credentialId}
            setCredentialId={(id) => {
              setCredentialId(id);
              saveCredentialId(id);
            }}
          />
        </details>
      </div>
    </div>
  );
}
export function AppShell() {
  return (
    <Entry>
      <ShellContent />
    </Entry>
  );
}
function ShellContent() {
  const pathname = useRouterState({ select: (state) => state.location.pathname });

  const session = useQuery({
    queryKey: ["owner-session"],
    queryFn: () => request("GET", "/owner/nodes"),
    retry: false,
    refetchInterval: 60000,
  });
  useQuery({
    queryKey: ["approvals"],
    queryFn: api.queue,
    enabled: session.isSuccess && !pathname.startsWith("/assistant"),
    retry: false,
    refetchInterval: 30000,
  });

  const isInitial = useRef(true);
  const prevPathname = useRef(pathname);

  useEffect(() => {
    if (isInitial.current) {
      isInitial.current = false;
      prevPathname.current = pathname;
      return;
    }
    if (prevPathname.current === pathname) {
      return;
    }
    prevPathname.current = pathname;

    if (window.location.hash) {
      return;
    }

    const main = document.getElementById("main-content");
    if (main) {
      main.focus();
    }
  }, [pathname]);

  useEffect(() => {
    if (location.pathname !== "/") return;
    if (/^#approvals(?:-title|-[a-f0-9]{64})?$/.test(location.hash))
      location.replace(`/approvals/${location.hash}`);
    else if (/^#alert-\d+$/.test(location.hash)) location.replace(`/machines/${location.hash}`);
  }, []);
  const navigation = (
    <>
      {areas.map(([to, label, icon]) => (
        <Link
          key={to}
          to={to}
          aria-label={to === "/workspaces" ? label : undefined}
          activeOptions={{ exact: to === "/" }}
          activeProps={{ "aria-current": "page" }}
        >
          <Icon name={icon} />
          {to === "/workspaces" ? (
            <>
              <span className="nav-full-label">{label}</span>
              <span className="nav-short-label" aria-hidden="true">
                {label}
              </span>
            </>
          ) : (
            label
          )}
          {to === "/approvals" && <ApprovalBadge />}
        </Link>
      ))}
    </>
  );
  return (
    <div className="app-shell">
      <a href="#main-content" className="skip-link">
        Skip to main content
      </a>
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark">
            <Icon />
          </div>
          <div>
            <strong>Canopy</strong>
            <small>Your garden</small>
          </div>
        </div>
        <nav aria-label="Main">{navigation}</nav>
        <div className="sidebar-foot">
          <div className="owner-row">
            <span className="avatar">O</span>
            <span>Owner · signed in with passkey</span>
          </div>
          <Panic run={() => api.post("/owner/panic")} />
        </div>
      </aside>
      <div className="topbar">
        <strong>Canopy</strong>
        <Panic compact run={() => api.post("/owner/panic")} />
      </div>
      <div id="main-content" className="page" tabIndex={-1}>
        {session.error && (
          <p role="status" className="connection-banner">
            Can’t reach your garden. Try again shortly.
          </p>
        )}
        <Outlet />
      </div>
      <nav className="bottom-bar" aria-label="Mobile navigation">
        {navigation}
      </nav>
    </div>
  );
}

function ApprovalBadge() {
  const client = useQueryClient();
  const [count, setCount] = useState(0);
  useEffect(() => {
    const update = () => {
      const rows = client.getQueryData(["approvals"]);
      setCount(Array.isArray(rows) ? rows.length : 0);
    };
    update();
    return client.getQueryCache().subscribe(update);
  }, [client]);
  return count > 0 ? (
    <span role="img" className="nav-badge" aria-label={`${count} pending approvals`}>
      {count}
    </span>
  ) : null;
}
