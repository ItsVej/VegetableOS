import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { request } from "@/lib/api";
import { signIn } from "@/lib/passkey";
import { Authentication } from "./authentication";
import { Home } from "./home";
import { Button } from "./ui/button";

export function Entry() {
  const [error, setError] = useState("");
  const [entered, setEntered] = useState(false);
  const [busy, setBusy] = useState(false);
  const status = useQuery({
    queryKey: ["auth-status"],
    queryFn: () => request("GET", "/auth/status") as Promise<{ owner: boolean; signed_in: boolean }>,
    retry: false,
    refetchInterval: 30000,
  });
  const refresh = () => {
    void status.refetch();
  };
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
          <Home />
        </div>
      )}
      {!signedIn && (
        <Container
          {...(entered ? { role: "dialog", "aria-modal": true, "aria-label": "Sign in again" } : {})}
          className={
            entered
              ? "fixed inset-0 z-50 flex items-center justify-center bg-background/95 p-6"
              : "mx-auto flex min-h-dvh max-w-lg flex-col justify-center px-6 py-12"
          }
        >
          {status.isPending ? (
            <p role="status">Opening your garden…</p>
          ) : status.error ? (
            <p role="alert">Your garden is unavailable. Please try again.</p>
          ) : !status.data?.owner ? (
            <Authentication
              welcome
              credentialId=""
              setCredentialId={(id) => {
                try {
                  localStorage.setItem("veg-public-credential-id", id);
                } catch {
                  /* Storage is optional. */
                }
              }}
              onSignedIn={refresh}
            />
          ) : (
            <section>
              <h1>Welcome back</h1>
              <p>Your garden is ready.</p>
              <Button
                ref={signInButton}
                disabled={busy}
                onClick={async () => {
                  setBusy(true);
                  setError("");
                  try {
                    await signIn();
                    refresh();
                  } catch {
                    setError("Sign-in did not finish. Please try your passkey again.");
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                Sign in with your passkey
              </Button>
              {error && <p role="alert">{error}</p>}
            </section>
          )}
        </Container>
      )}
    </>
  );
}
