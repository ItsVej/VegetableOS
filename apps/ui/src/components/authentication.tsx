import { ApiError, request } from "@/lib/api";
import { useCallback, useEffect, useRef, useState } from "react";
import { checkOrigin, config, credentialJSON, decode, signIn } from "@/lib/passkey";
import { Notifications } from "./notifications";
import { Button } from "./ui/button";
// Registration is node-verified; sign-in runs a separate passkey assertion.
export function Authentication({
  credentialId,
  setCredentialId,
  welcome = false,
  onSignedIn = () => {},
}: {
  credentialId: string;
  setCredentialId: (id: string) => void;
  welcome?: boolean;
  onSignedIn?: () => void;
}) {
  const [code, setCode] = useState("");
  const [result, setResult] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [registered, setRegistered] = useState(false);
  const [attempts, setAttempts] = useState<number>();
  const [recovery, setRecovery] = useState(false);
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
      setAttempts(status.attempts_left);
      setRecovery(status.expired === true || status.attempts_left === 0);
      return status.attempts_left;
    } catch (e) {
      if (!current()) return;
      // A 403 is definitive; a 503 reaches here only after the startup window.
      if (e instanceof ApiError && (e.status === 403 || e.status === 503)) setRecovery(true);
      else setError("Couldn't reach your garden — try again");
    }
  }, []);
  useEffect(() => {
    if (welcome) void refreshAttempts();
    return () => {
      refreshGeneration.current++;
    };
  }, [welcome, refreshAttempts]);
  async function login() {
    setBusy(true);
    setError("");
    try {
      await signIn();
      onSignedIn();
    } catch {
      setError("Your passkey is set up — sign in");
    } finally {
      setBusy(false);
    }
  }
  async function register() {
    setError("");
    setResult("");
    setBusy(true);
    let starting = false;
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
      const pk = options.publicKey;
      if (!pk || !pk.challenge) throw new Error("Import node/server-issued publicKey options");
      if (pk.rp?.id !== config.rpId) throw new Error("Registration RP mismatch");
      // Rebuild every nested object: pasted extensions and unknown fields never reach WebAuthn.
      const publicKey: PublicKeyCredentialCreationOptions = {
        challenge: decode(pk.challenge),
        rp: { id: config.rpId, name: pk.rp.name },
        user: { id: decode(pk.user.id), name: pk.user.name, displayName: pk.user.displayName },
        pubKeyCredParams: pk.pubKeyCredParams.map((p: PublicKeyCredentialParameters) => ({
          type: p.type,
          alg: p.alg,
        })),
        timeout: 60000,
        attestation: "none",
        authenticatorSelection: {
          ...(pk.authenticatorSelection?.authenticatorAttachment
            ? { authenticatorAttachment: pk.authenticatorSelection.authenticatorAttachment }
            : {}),
          ...(pk.authenticatorSelection?.residentKey
            ? { residentKey: pk.authenticatorSelection.residentKey }
            : {}),
          ...(pk.authenticatorSelection?.requireResidentKey !== undefined
            ? { requireResidentKey: pk.authenticatorSelection.requireResidentKey }
            : {}),
          userVerification: "required",
        },
        excludeCredentials: (pk.excludeCredentials ?? []).map((c: { id: string }) => ({
          type: "public-key",
          id: decode(c.id),
        })),
      };
      const credential = await navigator.credentials.create({ publicKey });
      const response = credentialJSON(credential);
      await request("POST", "/auth/bootstrap", { action: "finish", credential: response });
      setRegistered(true);
      setCode("");
      setResult("Your passkey is ready.");
      setCredentialId(response.id);
      await login();
    } catch (e) {
      if (!starting) {
        setError("Passkey wasn't created — try again");
      } else if (!(e instanceof ApiError) || e.status >= 500 || e.status === 408 || e.status === 429) {
        setError("Couldn't reach your garden — try again");
      } else {
        const left = await refreshAttempts();
        if (left !== undefined && left > 0) setError(`That code didn't work — ${attemptsLeft(left)}`);
      }
    } finally {
      setBusy(false);
      if (!starting) void refreshAttempts();
    }
  }
  if (!welcome)
    return (
      <section aria-label="Passkey">
        <Notifications />
        <label htmlFor="credential-id">Pinned public credential ID (base64url)</label>
        <input
          id="credential-id"
          value={credentialId}
          onChange={(e) => setCredentialId(e.target.value)}
          autoComplete="off"
        />
      </section>
    );
  return (
    <section aria-labelledby="auth-title">
      <h1 id="auth-title">Welcome to your garden</h1>
      <p>Enter your setup code, then create a passkey with Touch ID or your password manager.</p>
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
          />
          {attempts !== undefined && <p>{attemptsLeft(attempts)}</p>}
          <Button disabled={busy || !code || recovery} onClick={register}>
            Create your passkey
          </Button>
        </>
      )}
      {registered && (
        <Button disabled={busy} onClick={login}>
          Sign in
        </Button>
      )}
      {!registered && recovery ? (
        <p role="alert">
          Automatic setup is unavailable. You can continue using the{" "}
          <a href="https://github.com/ItsVej/VegetableOS/blob/master/docs/runbooks/access.md#root-console-recovery-fallback">
            root-console recovery guide
          </a>
          .
        </p>
      ) : error ? (
        <p role="alert">{error}</p>
      ) : null}
      {result && <p role="status">{result}</p>}
    </section>
  );
}

export function attemptsLeft(n: number) {
  return `${n} ${n === 1 ? "attempt" : "attempts"} left`;
}
