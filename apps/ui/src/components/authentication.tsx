import { useState } from "react";
import { checkOrigin, config, credentialJSON, decode, signIn } from "@/lib/passkey";
import { Notifications } from "./notifications";
import { Button } from "./ui/button";
// Registration consumes trusted root-console options and never mints a hub session.
export function Authentication({
  credentialId,
  setCredentialId,
}: {
  credentialId: string;
  setCredentialId: (id: string) => void;
}) {
  const [input, setInput] = useState("");
  const [result, setResult] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function register() {
    setError("");
    setResult("");
    setBusy(true);
    try {
      checkOrigin();
      const options = JSON.parse(input);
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
          authenticatorAttachment: pk.authenticatorSelection?.authenticatorAttachment,
          residentKey: pk.authenticatorSelection?.residentKey,
          requireResidentKey: pk.authenticatorSelection?.requireResidentKey,
          userVerification: "required",
        },
        excludeCredentials: (pk.excludeCredentials ?? []).map((c: { id: string }) => ({
          type: "public-key",
          id: decode(c.id),
        })),
      };
      const credential = await navigator.credentials.create({ publicKey });
      setResult(JSON.stringify(credentialJSON(credential), null, 2));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section aria-labelledby="auth-title">
      <h2 id="auth-title">Owner passkey</h2>
      <p>
        RP: {config.rpId} · Origin: {config.origin}
      </p>
      <p>
        Registration begins at the first bed’s trusted root console. Import its options, then return the
        response to register-finish within 120 seconds. Additional beds import the same public pin.
      </p>
      <p>Sign in with the pinned owner passkey after Cloudflare Access. Sign-in never approves an action.</p>
      <Button
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          setError("");
          try {
            await signIn();
            setResult("Signed in for five minutes.");
          } catch (e) {
            setError(String(e));
          } finally {
            setBusy(false);
          }
        }}
      >
        Sign in with passkey
      </Button>
      <Notifications />
      <label htmlFor="credential-id">Pinned public credential ID (base64url)</label>
      <input
        id="credential-id"
        value={credentialId}
        onChange={(e) => setCredentialId(e.target.value)}
        autoComplete="off"
      />
      <label htmlFor="ceremony">Root-console registration options (JSON)</label>
      <textarea id="ceremony" value={input} onChange={(e) => setInput(e.target.value)} />
      <div className="actions">
        <Button disabled={busy || !input} onClick={register}>
          Register passkey
        </Button>
      </div>
      {error && <p role="alert">{error}</p>}
      {result && (
        <>
          <label htmlFor="ceremony-response">Passkey response — return to the issuing verifier</label>
          <textarea id="ceremony-response" readOnly value={result} />
        </>
      )}
    </section>
  );
}
