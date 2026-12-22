import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Outlet, useRouter, useRouterState } from "@tanstack/react-router";
import { type Ref, useEffect, useRef, useState } from "react";
import { api } from "@/lib/api";
import { hubStale, useHubLink } from "@/lib/hub-link";
import { followHash, inAppHref } from "@/lib/in-app-links";
import { useMachines } from "@/lib/machines";
import { saveCredentialId, signIn } from "@/lib/passkey";
import { Authentication } from "./authentication";
import { ConsoleRegistration } from "./console-registration";
import { Entry } from "./entry";
import { LostPasskey } from "./lost-passkey";
import { HubLinkNotice } from "./hub-link";
import { Panic } from "./panic";
import { Button } from "./ui/button";

export function Icon({ name = "machines" }: { name?: string }) {
  const paths: Record<string, string> = {
    today:
      "M12 3v2m0 14v2M3 12h2m14 0h2M5.6 5.6 7 7m10 10 1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0",
    approvals: "m12 3 8 3v6c0 5-8 9-8 9s-8-4-8-9V6z m-4 9 3 3 5-6",
    machines: "M12 21v-9M12 16C3 16 3 8 3 8s9-1 9 8Zm0-4c0-9 9-9 9-9s1 9-9 9Z",
    workspaces: "M3 4h7v6H3zM14 4h7v6h-7zM3 14h7v6H3zM14 14h7v6h-7z",
    settings:
      "M10.5 3 13.5 3 14.1 5.6 15.1 6 17.4 4.6 19.4 6.6 18 8.9 18.4 9.9 21 10.5 21 13.5 18.4 14.1 18 15.1 19.4 17.4 17.4 19.4 15.1 18 14.1 18.4 13.5 21 10.5 21 9.9 18.4 8.9 18 6.6 19.4 4.6 17.4 6 15.1 5.6 14.1 3 13.5 3 10.5 5.6 9.9 6 8.9 4.6 6.6 6.6 4.6 8.9 6 9.9 5.6ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z",
    alert: "M3 18 11 4c.5-1 1.5-1 2 0l8 14c.5 1 0 2-1 2H4c-1 0-1.5-1-1-2ZM12 9v4m0 3h.01",
    pause: "M8 5H5v14h3V5Zm11 0h-3v14h3V5Z",
    "arrow-right": "M4 12h16m-6-6 6 6-6 6",
    minus: "M5 12h14",
    check: "m5 12 4 4L20 5",
    drive: "M4 4h16v16H4zM4 14h16m-4 3h.01",
    close: "m6 6 12 12M6 18 18 6",
    plus: "M12 5v14M5 12h14",
    key: "M15 10a5 5 0 1 0 0 .1M15 10h7m-3 0v4m3-4v3",
    "arrow-left": "M20 12H4m6-6-6 6 6 6",
    more: "M12 6h.01M12 12h.01M12 18h.01",
    shield: "m12 3 8 3v6c0 5-8 9-8 9s-8-4-8-9V6z",
  };
  return (
    <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
      <path d={paths[name] ?? paths.machines} />
    </svg>
  );
}
const areas = [
  ["/models", "Models", "key"],
  ["/workspaces", "Workspaces", "workspaces"],
  ["/settings", "Settings", "settings"],
] as const;
export function FirstRun({ onSuccess }: { onSuccess: () => Promise<void> }) {
  return (
    <div className="auth-card">
      <div className="brand-mark">
        <Icon />
      </div>
      <Authentication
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
        <h1>{overlay ? "Welcome back" : "Sign in to Canopy"}</h1>
        <p>Your garden of private workspaces</p>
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
        <LostPasskey />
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
  const client = useQueryClient();
  const pathname = useRouterState({ select: (state) => state.location.pathname });

  // The machine list is the shell's heartbeat: every screen needs it, and it polls.
  const session = useMachines();
  const stale = hubStale(useHubLink());
  useQuery({
    queryKey: ["approvals"],
    queryFn: api.queue,
    enabled: session.isSuccess,
    retry: false,
    refetchInterval: 30000,
  });

  // Plain links anywhere in the app go through the router instead of reloading the document.
  const router = useRouter();
  useEffect(() => {
    const onClick = (event: MouseEvent) => {
      const href = inAppHref(event);
      if (!href) return;
      event.preventDefault();
      void router.navigate({ href });
    };
    document.addEventListener("click", onClick);
    return () => document.removeEventListener("click", onClick);
  }, [router]);

  const hash = useRouterState({ select: (state) => state.location.hash });
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new page with the same hash is a new target
  useEffect(() => followHash(hash), [hash, pathname]);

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

  const navigation = (
    <>
      {areas.map(([to, label, icon]) => (
        <Link
          key={to}
          to={to === "/settings" ? "/settings/approvals" : to}
          aria-label={to === "/workspaces" ? label : undefined}
          aria-current={to === "/settings" && pathname.startsWith("/settings") ? "page" : undefined}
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
          {to === "/settings" && <ApprovalBadge />}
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
        <div className="sidebar-inner">
          <a className="brand" href="/workspaces" aria-label="Canopy VegetableOS home">
            <span className="brand-mark" aria-hidden="true">
              <Icon />
            </span>
            <span className="brand-text">
              <strong>Canopy</strong> <small>VegetableOS</small>
            </span>
          </a>
          <nav aria-label="Main">{navigation}</nav>
          <div className="sidebar-foot">
            <Panic
              run={() => api.post("/owner/panic")}
              onSettled={() => void client.invalidateQueries({ queryKey: ["start-work"] })}
            />
          </div>
        </div>
      </aside>
      <header className="topbar">
        <a className="brand" href="/workspaces" aria-label="Canopy home">
          <span className="brand-mark" aria-hidden="true">
            <Icon />
          </span>
          <strong>Canopy</strong>
        </a>
        <Panic
          compact
          run={() => api.post("/owner/panic")}
          onSettled={() => void client.invalidateQueries({ queryKey: ["start-work"] })}
        />
      </header>
      <div id="main-content" className="page" tabIndex={-1} data-hub={stale ? "stale" : undefined}>
        <HubLinkNotice />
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
