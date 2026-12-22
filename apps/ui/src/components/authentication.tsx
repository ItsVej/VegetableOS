import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError, request } from "@/lib/api";
import { passkeyReplaced, replacingPasskey } from "@/lib/new-passkey";
import { checkOrigin, createOwnerCredential, credentialJSON, signIn } from "@/lib/passkey";
import { ConsoleRegistration } from "./console-registration";
import { Button } from "./ui/button";

// Registration is node-verified; sign-in runs a separate passkey assertion.
export function Authentication({
  credentialId,
  setCredentialId,
  onSignedIn = () => {},
}: {
  credentialId: string;
  setCredentialId: (id: string) => void;
  onSignedIn?: () => void;
}) {
  const [replacing] = useState(replacingPasskey);
  const [code, setCode] = useState("");
  const [result, setResult] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [registered, setRegistered] = useState(false);
  // No answer came: the new passkey may work already, or the code may still be good.
  const [unsure, setUnsure] = useState(false);
  const [attempts, setAttempts] = useState<number>();
  const [recovery, setRecovery] = useState(false);
  const [unavailable, setUnavailable] = useState(false);
  const [showRecoveryBridge, setShowRecoveryBridge] = useState(false);
  const refreshGeneration = useRef(0);
  const refreshAttempts = useCallback(async () => {
    // A newer refresh, or unmounting, supersedes this one's retry loop.
    const mine = ++refreshGeneration.current;
    const current = () => refreshGeneration.current === mine;
    try {
      const ask = () => request("POST", "/auth/bootstrap", { action: "status" });
      const deadline = Date.now() + 60_000;
      let delay = 1_000;
      const retry = async (): Promise<{ attempts_left?: number; expired?: boolean }> => {
        try {
          return (await ask()) as { attempts_left?: number; expired?: boolean };
        } catch (e) {
          if (!(e instanceof ApiError && e.status === 503) || Date.now() >= deadline || !current()) throw e;
          setError("Your garden is still starting — trying again shortly");
          await new Promise((resolve) => setTimeout(resolve, Math.min(delay, deadline - Date.now())));
          delay = Math.min(delay * 2, 8_000);
          return retry();
        }
      };
      // Retry other failures (network blips, Cloudflare 5xx) once; 503s get a
      // full startup window before recovery; 403 is definitive.
      const status = await retry().catch((e) => {
        if (e instanceof ApiError && (e.status === 403 || e.status === 503)) throw e;
        return retry();
      });
      if (!current()) return;
      setError((current) => (current.includes("still starting") ? "" : current));
      setUnavailable(false);
      setAttempts(status.attempts_left);
      setRecovery(status.expired === true || status.attempts_left === 0);
      return status.attempts_left;
    } catch (e) {
      if (!current()) return;
      // 403 is definitive; a 503 reaches here only after the startup window.
      if (e instanceof ApiError && e.status === 403) {
        setRecovery(true);
        setUnavailable(false);
      } else if (e instanceof ApiError && e.status === 503) {
        setUnavailable(true);
        setRecovery(false);
        setError("");
      } else {
        setError("Couldn't reach your garden — try again");
      }
    }
  }, []);
  useEffect(() => {
    void refreshAttempts();
    return () => {
      refreshGeneration.current++;
    };
  }, [refreshAttempts]);
  async function login() {
    setBusy(true);
    setError("");
    try {
      await signIn();
      passkeyReplaced();
      onSignedIn();
    } catch {
      setError(
        unsure
          ? "That didn't sign you in. Try again, or choose Create your passkey to use your code."
          : "Your passkey is set up — sign in",
      );
    } finally {
      setBusy(false);
    }
  }
  async function register() {
    setError("");
    setResult("");
    setBusy(true);
    let starting = false;
    let started = false;
    let unanswered = false;
    try {
      checkOrigin();
      const canonical = code.toLowerCase().replace(/[^0-9a-f]/g, "");
      if (canonical.length !== 32) {
        setError("Enter all 32 hexadecimal characters of your setup code.");
        return;
      }
      starting = true;
      const options = (await request("POST", "/auth/bootstrap", { action: "start", code: canonical })) as {
        publicKey: {
          challenge: string;
          rp: { id: string; name: string };
          user: { id: string; name: string; displayName: string };
          pubKeyCredParams: PublicKeyCredentialParameters[];
          authenticatorSelection?: AuthenticatorSelectionCriteria;
          excludeCredentials?: { id: string }[];
        };
      };
      starting = false;
      started = true;
      let credential: Awaited<ReturnType<typeof createOwnerCredential>>;
      try {
        credential = await createOwnerCredential(options.publicKey);
      } catch (e) {
        setError(
          e instanceof Error && e.name === "InvalidStateError"
            ? "This device already has your current passkey. Sign in with it."
            : "Passkey creation was cancelled or interrupted. Your setup code was not used up — choose Create your passkey to try again.",
        );
        return;
      }
      const response = credentialJSON(credential);
      try {
        await request("POST", "/auth/bootstrap", { action: "finish", credential: response });
      } catch {
        if (replacing) {
          // There is an owner either way. Only the code tells whether it was used.
          try {
            await request("POST", "/auth/bootstrap", { action: "status" });
            setError(
              "Your new passkey was not saved. If your code is still valid, choose Create your passkey to try again.",
            );
          } catch {
            unanswered = true;
            setUnsure(true);
            setError("Your new passkey may work already. Choose Sign in to check.");
          }
          return;
        }
        try {
          const status = (await request("GET", "/auth/status")) as { owner: boolean };
          if (status.owner) {
            setRegistered(true);
            setCode("");
            setError("Your passkey may already be registered. Choose Sign in to check.");
            return;
          }
          await refreshAttempts();
          setError(
            "Registration did not finish. If your setup code is still valid, choose Create your passkey to try again.",
          );
        } catch {
          setError(
            "We could not confirm whether your passkey was registered. Reconnect to your garden before trying again.",
          );
        }
        return;
      }
      // Reloading must not ask for the used code again, also when signing in fails.
      passkeyReplaced();
      setUnsure(false);
      setRegistered(true);
      setCode("");
      setResult("Your passkey is ready.");
      setCredentialId(response.id);
      await login();
    } catch (e) {
      if (started) {
        setError("Passkey setup could not finish. Check your connection before trying again.");
      } else if (!starting) {
        setError("Couldn't start passkey setup — try again");
      } else if (!(e instanceof ApiError) || e.status >= 500 || e.status === 408 || e.status === 429) {
        setError("Couldn't reach your garden — try again");
      } else {
        const left = await refreshAttempts();
        if (left !== undefined && left > 0) setError(`That code didn't work — ${attemptsLeft(left)}`);
      }
    } finally {
      setBusy(false);
      if (!starting && !unanswered) void refreshAttempts();
    }
  }
  return (
    <section aria-label="Passkey setup" className="auth-flow">
      {replacing ? (
        <>
          <h1>Make a new passkey</h1>
          <p id="bootstrap-code-provenance" className="welcome-intro muted">
            It replaces the passkey you lost. Enter the code that <code>veg owner recover</code> shows on your
            computer.
          </p>
          {!registered && !unsure && (
            <p className="muted">
              Made your new passkey already? <a href="/">Sign in</a>.
            </p>
          )}
        </>
      ) : (
        <>
          <h1>Welcome to your garden</h1>
          <p className="welcome-intro muted">Create your passkey to securely manage your computers.</p>
        </>
      )}
      {!registered && (
        <>
          <label htmlFor="bootstrap-code">Setup code</label>
          <input
            id="bootstrap-code"
            type="text"
            autoCapitalize="off"
            spellCheck={false}
            autoComplete="one-time-code"
            placeholder="0000-0000-0000-0000-0000-0000-0000-0000"
            className="font-mono tracking-wide"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            aria-invalid={!!error || recovery}
            aria-describedby={`bootstrap-code-provenance${error || recovery || unavailable ? " bootstrap-code-error" : ""}`}
          />
          {attempts !== undefined && <p>{attemptsLeft(attempts)}</p>}
          <div className="flex gap-2 items-center my-2">
            <Button disabled={busy || !code || recovery || unavailable} onClick={register}>
              Create your passkey
            </Button>
            {unavailable && (
              <Button type="button" variant="outline" disabled={busy} onClick={() => void refreshAttempts()}>
                Check again
              </Button>
            )}
          </div>
        </>
      )}
      {(registered || unsure) && (
        <Button disabled={busy} onClick={login}>
          Sign in
        </Button>
      )}
      {!registered && unavailable && !recovery ? (
        <p role="status" id="bootstrap-code-error">
          Your garden is still starting up or temporarily unreachable. Check your hub connection, then check
          again.
        </p>
      ) : !registered && recovery && replacing ? (
        <p role="alert" id="bootstrap-code-error">
          This code no longer works. Run <code>veg owner recover</code> again for a new one.
        </p>
      ) : !registered && recovery ? (
        <div role="alert" id="bootstrap-code-error" className="space-y-2">
          <p>
            Automatic setup is unavailable or the code has expired. Recovery requires trusted local access to
            the hub. Follow the{" "}
            <a href="https://github.com/ItsVej/VegetableOS/blob/master/docs/runbooks/access.md#root-console-recovery-fallback">
              root-console recovery guide
            </a>
            .
          </p>
          <Button type="button" variant="outline" size="sm" onClick={() => setShowRecoveryBridge(true)}>
            Open root console recovery
          </Button>
        </div>
      ) : error ? (
        <p role="alert" id="bootstrap-code-error">
          {error}
        </p>
      ) : null}
      {result && <p role="status">{result}</p>}
      {!replacing && (
        <>
          <details id="bootstrap-code-provenance" className="provenance-disclosure my-2 text-sm text-muted">
            <summary>Where do I find my setup code?</summary>
            <p className="mt-1">
              Your setup code was generated when you ran <code>veg iso personalize --fleet</code> on your
              personal computer. It was shown once at the end of installer preparation; look for your saved
              copy. This single-use code expires after 14 days and completes when your passkey is saved. If
              registration is cancelled or interrupted before finishing, you can try again with the same code;
              only the latest ceremony can finish. Your passkey stays securely on your device or chosen
              password manager. Your hub verifies your passkey; agents cannot approve changes.
            </p>
          </details>
          <details className="lost-code-disclosure my-2 text-sm text-muted">
            <summary>Lost code?</summary>
            <p className="mt-1">
              If you did not save your setup code or it was lost, you can recover access locally from the hub
              root console. Follow the{" "}
              <a
                href="https://github.com/ItsVej/VegetableOS/blob/master/docs/runbooks/access.md#root-console-recovery-fallback"
                target="_blank"
                rel="noopener noreferrer"
              >
                console fallback runbook
              </a>
              . Recovery commands and secrets are never displayed or reset remotely over the network.
            </p>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="mt-2"
              onClick={() => setShowRecoveryBridge((v) => !v)}
            >
              {showRecoveryBridge ? "Hide root console recovery" : "Use root console recovery on this device"}
            </Button>
          </details>
        </>
      )}
      {showRecoveryBridge && (
        <ConsoleRegistration credentialId={credentialId} setCredentialId={setCredentialId} />
      )}
    </section>
  );
}

export function attemptsLeft(n: number) {
  return `${n} ${n === 1 ? "attempt" : "attempts"} left`;
}
