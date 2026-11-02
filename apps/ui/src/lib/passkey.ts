import { type Pending, request } from "./api";
import { verifiedChallenge } from "./approval";
export const config = {
  get rpId() {
    return location.hostname;
  },
  get origin() {
    return location.origin;
  },
};
export function checkOrigin() {
  if (
    new URL(location.origin).protocol !== "https:" ||
    new URL(location.origin).hostname !== location.hostname
  )
    throw new Error("Passkeys require the exact HTTPS origin and RP hostname");
}
export function decode(value: string): Uint8Array<ArrayBuffer> {
  return Uint8Array.from(atob(value.replace(/-/g, "+").replace(/_/g, "/")), (x) => x.charCodeAt(0));
}
export function encode(value: ArrayBuffer) {
  return btoa(String.fromCharCode(...new Uint8Array(value)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}
export function credentialJSON(credential: Credential | null) {
  if (!(credential instanceof PublicKeyCredential)) throw new Error("Passkey ceremony cancelled");
  const response = credential.response;
  const common = {
    id: credential.id,
    rawId: encode(credential.rawId),
    type: credential.type,
    clientExtensionResults: credential.getClientExtensionResults(),
  };
  if (response instanceof AuthenticatorAttestationResponse)
    return {
      ...common,
      response: {
        clientDataJSON: encode(response.clientDataJSON),
        attestationObject: encode(response.attestationObject),
        transports: response.getTransports(),
      },
    };
  if (response instanceof AuthenticatorAssertionResponse)
    return {
      ...common,
      response: {
        clientDataJSON: encode(response.clientDataJSON),
        authenticatorData: encode(response.authenticatorData),
        signature: encode(response.signature),
        userHandle: response.userHandle ? encode(response.userHandle) : null,
      },
    };
  throw new Error("Unsupported passkey response");
}
export async function signOperation(pending: Pending, credentialId: string) {
  checkOrigin();
  credentialId ||= storedCredentialId();
  const challenge = await verifiedChallenge(pending);
  // Without a remembered credential ID (a session from another browser, or
  // cleared storage) let the browser offer this site's passkeys. The node still
  // verifies the assertion against its pinned owner key, so this widens nothing.
  const assertion = credentialJSON(
    await navigator.credentials.get({
      publicKey: {
        challenge,
        rpId: config.rpId,
        userVerification: "required",
        timeout: 60000,
        allowCredentials: credentialId ? [{ type: "public-key", id: decode(credentialId) }] : [],
      },
    }),
  );
  return assertion;
}

export async function signIn() {
  checkOrigin();
  const options = (await request("POST", "/auth/start")) as {
    id: string;
    publicKey: { challenge: string; rpId: string; allowCredentials: { id: string }[] };
  };
  const pk = options.publicKey;
  const challenge = decode(pk.challenge);
  if (challenge.length !== 48 || pk.rpId !== config.rpId)
    throw new Error("Sign-in requires a 48-byte server challenge and the exact RP hostname");
  const assertion = credentialJSON(
    await navigator.credentials.get({
      publicKey: {
        challenge,
        rpId: pk.rpId,
        userVerification: "required",
        timeout: 120000,
        allowCredentials: pk.allowCredentials.map((c) => ({ type: "public-key", id: decode(c.id) })),
      },
    }),
  );
  await request("POST", "/auth/finish", { id: options.id, assertion });
  // Approvals sign with this exact passkey; remember its public ID here too.
  saveCredentialId(assertion.id);
}

export async function createOwnerCredential(pk: {
  challenge: string;
  rp: { id: string; name: string };
  user: { id: string; name: string; displayName: string };
  pubKeyCredParams: PublicKeyCredentialParameters[];
  authenticatorSelection?: AuthenticatorSelectionCriteria;
  excludeCredentials?: { id: string }[];
}) {
  checkOrigin();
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

  return credential;
}

export function storedCredentialId() {
  try {
    return localStorage.getItem("veg-public-credential-id") ?? "";
  } catch {
    return "";
  }
}

/** Remember the owner's public credential ID only after the node accepted it. */
export function saveCredentialId(id: string) {
  try {
    localStorage.setItem("veg-public-credential-id", id);
  } catch {
    /* Storage is optional. */
  }
}
