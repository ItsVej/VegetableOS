import { request, type Pending } from "./api";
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
  if (!credentialId) throw new Error("Import the pinned public credential ID first");
  const challenge = await verifiedChallenge(pending);
  return credentialJSON(
    await navigator.credentials.get({
      publicKey: {
        challenge,
        rpId: config.rpId,
        userVerification: "required",
        timeout: 60000,
        allowCredentials: [{ type: "public-key", id: decode(credentialId) }],
      },
    }),
  );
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
}
