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

/** Verify the candidate against an assertion obtained directly from this browser,
 * before asking the CURRENT key to authorise anything. The relay cannot substitute
 * either the candidate public key or the signed candidate digest. */
export async function proveReplacement(pending: Pending, candidateJSON: string) {
  const candidate = JSON.parse(candidateJSON) as {
    rp: string;
    origin: string;
    credential: {
      cred_id: string;
      cred: {
        type_: string;
        key: {
          EC_EC2?: { curve: string; x: string | number[]; y: string | number[] };
          EC_OKP?: { curve: string; x: string | number[] };
        };
      };
    };
  };
  const digest = hexBytes(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(candidateJSON))),
  );
  if (
    pending.operation.parameters.credential !== digest ||
    candidate.rp !== config.rpId ||
    candidate.origin !== config.origin
  )
    throw new Error("Replacement candidate digest or origin mismatch");
  const assertion = await signOperation(pending, candidate.credential.cred_id);
  await verifyReplacementProof(candidateJSON, pending, assertion);
  return assertion;
}
const hexBytes = (bytes: Uint8Array) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
export async function verifyReplacementProof(
  candidateJSON: string,
  pending: Pending,
  assertion: ReturnType<typeof credentialJSON>,
) {
  const candidate = JSON.parse(candidateJSON) as {
    rp: string;
    origin: string;
    credential: {
      cred_id: string;
      cred: {
        type_: string;
        key: {
          EC_EC2?: { curve: string; x: string | number[]; y: string | number[] };
          EC_OKP?: { curve: string; x: string | number[] };
        };
      };
    };
  };
  const digest = hexBytes(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(candidateJSON))),
  );
  if (
    pending.operation.parameters.credential !== digest ||
    candidate.rp !== config.rpId ||
    candidate.origin !== config.origin ||
    assertion.id !== candidate.credential.cred_id ||
    !("signature" in assertion.response)
  )
    throw new Error("Replacement candidate mismatch");
  const challenge = await verifiedChallenge(pending);
  const client = decode(assertion.response.clientDataJSON);
  const data = JSON.parse(new TextDecoder().decode(client)) as {
    type: string;
    origin: string;
    challenge: string;
    crossOrigin?: boolean;
  };
  const auth = decode(assertion.response.authenticatorData ?? "");
  const rpHash = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(config.rpId)));
  if (
    data.type !== "webauthn.get" ||
    data.origin !== config.origin ||
    data.challenge !== encode(challenge.buffer) ||
    data.crossOrigin === true ||
    auth.length < 37 ||
    ((auth[32] || 0) & 5) !== 5 ||
    !rpHash.every((b, i) => b === auth[i])
  )
    throw new Error("Replacement proof mismatch");
  const cose = candidate.credential.cred;
  const ec = cose.key.EC_EC2,
    ed = cose.key.EC_OKP;
  const b64 = (value: string | number[]) => {
    const bytes = typeof value === "string" ? decode(value) : Uint8Array.from(value);
    if (bytes.length !== 32) throw new Error("Invalid replacement key coordinate");
    return encode(bytes.buffer);
  };
  const jwk: JsonWebKey =
    ec && cose.type_ === "ES256" && ec.curve === "SECP256R1"
      ? { kty: "EC", crv: "P-256", x: b64(ec.x), y: b64(ec.y) }
      : ed && cose.type_ === "EDDSA" && ed.curve === "ED25519"
        ? { kty: "OKP", crv: "Ed25519", x: b64(ed.x) }
        : (() => {
            throw new Error("Unsupported replacement key");
          })();
  const algorithm = ec ? { name: "ECDSA", namedCurve: "P-256" } : { name: "Ed25519" };
  const key = await crypto.subtle.importKey("jwk", jwk, algorithm, false, ["verify"]);
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", client));
  const signed = new Uint8Array(auth.length + hash.length);
  signed.set(auth);
  signed.set(hash, auth.length);
  let signature = decode(assertion.response.signature);
  if (ec) signature = p256Signature(signature);
  if (
    !(await crypto.subtle.verify(
      ec ? { name: "ECDSA", hash: "SHA-256" } : { name: "Ed25519" },
      key,
      signature,
      signed,
    ))
  )
    throw new Error("New passkey proof refused; the candidate key differs from your passkey");
}
// WebAuthn ES256 uses DER; WebCrypto uses fixed-width r || s (IEEE P1363).
function p256Signature(der: Uint8Array): Uint8Array<ArrayBuffer> {
  if (der[0] !== 0x30 || der[1] !== der.length - 2) throw new Error("Invalid ES256 proof");
  const raw = new Uint8Array(64);
  let offset = 2;
  for (let part = 0; part < 2; part++) {
    if (der[offset++] !== 2) throw new Error("Invalid ES256 integer");
    const length = der[offset++] || 0;
    let bytes = der.slice(offset, offset + length);
    offset += length;
    if (bytes.length !== length || !length || (bytes[0] || 0) & 0x80)
      throw new Error("Invalid ES256 integer");
    if (bytes.length === 33 && bytes[0] === 0) bytes = bytes.slice(1);
    if (bytes.length > 32) throw new Error("Invalid ES256 width");
    raw.set(bytes, part * 32 + 32 - bytes.length);
  }
  if (offset !== der.length) throw new Error("Invalid ES256 trailing bytes");
  return raw;
}
