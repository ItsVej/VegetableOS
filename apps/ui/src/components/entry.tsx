import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { ApiError, request } from "@/lib/api";
import { replacingPasskey } from "@/lib/new-passkey";
import { FirstRun, SignIn } from "./shell";

export function Entry({ children }: { children: ReactNode }) {
  const client = useQueryClient();
  const [entered, setEntered] = useState(false);
  const status = useQuery({
    queryKey: ["auth-status"],
    queryFn: () => request("GET", "/auth/status") as Promise<{ owner: boolean; signed_in: boolean }>,
    retry: false,
    refetchInterval: 30000,
  });
  const refresh = async () => {
    await status.refetch();
    void client.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "auth-status" });
  };
  useEffect(
    () =>
      client.getQueryCache().subscribe((event) => {
        // A 401/403 from one feature is not proof the session ended (a feature can be
        // unavailable on this machine). Ask the hub, once per failure, and let it decide.
        if (
          event.type === "updated" &&
          event.action.type === "error" &&
          event.query.queryKey[0] !== "auth-status" &&
          event.action.error instanceof ApiError &&
          [401, 403].includes(event.action.error.status) &&
          client.getQueryData<{ signed_in: boolean }>(["auth-status"])?.signed_in !== false
        ) {
          // Concurrent refusals share one status request; none once already signed out.
          void client.refetchQueries({ queryKey: ["auth-status"] }, { cancelRefetch: false });
        }
      }),
    [client],
  );
  const signedIn = !!(status.data?.owner && status.data.signed_in);
  const signInButton = useRef<HTMLButtonElement>(null);
  const overlayOpen = entered && !signedIn;
  useEffect(() => {
    if (!overlayOpen) return;
    const previous = document.activeElement;
    signInButton.current?.focus();
    return () => {
      if (previous instanceof HTMLElement) previous.focus();
    };
  }, [overlayOpen]);
  const Container = entered ? "div" : "main";
  if (signedIn && !entered) setEntered(true);
  return (
    <>
      {entered && (
        <div data-testid="home" inert={!signedIn}>
          {children}
        </div>
      )}
      {!signedIn && (
        <Container
          {...(entered ? { role: "dialog", "aria-modal": true, "aria-label": "Sign in again" } : {})}
          className={
            entered ? "fixed inset-0 z-50 flex items-center justify-center bg-background/95 p-6" : "auth"
          }
        >
          {status.isPending ? (
            <p role="status">Opening your garden…</p>
          ) : status.error &&
            !(status.error instanceof ApiError && [401, 403].includes(status.error.status)) ? (
            <div role="alert" className="auth-unreachable">
              <h1>Couldn’t reach your garden.</h1>
              <p>
                Check this device’s connection first. If that is fine, check your hub’s power and network
                cable.
              </p>
              <button type="button" disabled={status.isFetching} onClick={() => void status.refetch()}>
                {status.isFetching ? "Trying…" : "Try again"}
              </button>
            </div>
          ) : status.data && (!status.data.owner || replacingPasskey()) ? (
            <FirstRun onSuccess={refresh} />
          ) : (
            <SignIn onSuccess={refresh} buttonRef={signInButton} overlay={entered} />
          )}
        </Container>
      )}
    </>
  );
}
