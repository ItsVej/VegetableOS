import { webcrypto } from "node:crypto";
import { hex, operationDigest } from "./approval";
import { config, signOperation } from "./passkey";

class Assertion {
  clientDataJSON = new Uint8Array([1]).buffer;
  authenticatorData = new Uint8Array([2]).buffer;
  signature = new Uint8Array([3]).buffer;
  userHandle = null;
}
class Attestation {}
class Credential {
  id = "AQ";
  rawId = new Uint8Array([1]).buffer;
  type = "public-key";
  response = new Assertion();
  getClientExtensionResults() {
    return {};
  }
}
beforeEach(() => {
  vi.stubGlobal("crypto", webcrypto);
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  vi.stubGlobal("PublicKeyCredential", Credential);
  vi.stubGlobal("AuthenticatorAssertionResponse", Assertion);
  vi.stubGlobal("AuthenticatorAttestationResponse", Attestation);
});
afterEach(() => vi.unstubAllGlobals());
it("asks the pinned credential for UV over the recomputed digest and serializes the response", async () => {
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: {},
    id: Array(32).fill(1),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  const digest = await operationDigest(operation);
  const get = vi.fn().mockResolvedValue(new Credential());
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { get } });
  const result = await signOperation({ operation, digest: hex(digest) }, "AQ");
  expect(get).toHaveBeenCalledWith({
    publicKey: {
      challenge: digest,
      rpId: config.rpId,
      userVerification: "required",
      timeout: 60000,
      allowCredentials: [{ type: "public-key", id: new Uint8Array([1]) }],
    },
  });
  expect(result).toEqual({
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", authenticatorData: "Ag", signature: "Aw", userHandle: null },
  });
  vi.stubGlobal("location", { origin: "http://owner.example.test", hostname: "owner.example.test" });
  await expect(signOperation({ operation, digest: hex(digest) }, "AQ")).rejects.toThrow("exact HTTPS origin");
  expect(get).toHaveBeenCalledOnce();
});

it("offers this site's passkeys when no credential ID is remembered, then remembers it", async () => {
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: {},
    id: Array(32).fill(2),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  const digest = await operationDigest(operation);
  const get = vi.fn().mockResolvedValue(new Credential());
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { get } });
  localStorage.removeItem("veg-public-credential-id");
  const result = await signOperation({ operation, digest: hex(digest) }, "");
  expect(get.mock.calls[0]?.[0].publicKey.allowCredentials).toEqual([]);
  expect(get.mock.calls[0]?.[0].publicKey.userVerification).toBe("required");
  expect(result.id).toBe("AQ");
  // Nothing is remembered until the node accepts the approval.
  expect(localStorage.getItem("veg-public-credential-id")).toBeNull();
  // A remembered ID is used even when the page loaded before it was saved.
  localStorage.setItem("veg-public-credential-id", "AQ");
  await signOperation({ operation, digest: hex(digest) }, "");
  expect(get.mock.calls[1]?.[0].publicKey.allowCredentials).toEqual([
    { type: "public-key", id: new Uint8Array([1]) },
  ]);
});
it("exposes assertions only through reviewed approval flows with a browser-computed digest", async () => {
  const { globSync, readFileSync } = await import("node:fs");
  const { cleanup, fireEvent, render, screen, waitFor } = await import("@testing-library/react");
  const { ApprovalScreen } = await import("@/components/approval");
  const { Authentication } = await import("@/components/authentication");
  // Guard every UI source path, including future panels, against another assertion entry point.
  const sources = globSync("src/**/*.{ts,tsx}").filter((p) => !p.includes(".test."));
  expect(sources.filter((p) => /navigator\.credentials\.get\s*\(/.test(readFileSync(p, "utf8")))).toEqual([
    "src/lib/passkey.ts",
  ]);
  expect(sources.filter((p) => /\bsignOperation\s*\(/.test(readFileSync(p, "utf8"))).sort()).toEqual([
    "src/components/approval.tsx",
    "src/components/replace-passkey.tsx",
    "src/components/updates.tsx",
    "src/lib/passkey.ts",
    "src/routes/adopt/-adopt.tsx",
  ]);
  const get = vi.fn().mockResolvedValue(new Credential());
  const create = vi.fn().mockResolvedValue(null);
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { get, create } });
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        publicKey: { challenge: btoa("\0".repeat(32)), rp: { id: "wrong.example.test" } },
      }),
    }),
  );
  render(<Authentication credentialId="AQ" setCredentialId={vi.fn()} />);
  expect(screen.queryByText("Use root-console options")).not.toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Setup code"), { target: { value: "one-time-code" } });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Enter all 32 hexadecimal characters");
  expect(get).not.toHaveBeenCalled();
  expect(create).not.toHaveBeenCalled();
  cleanup();
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: {},
    id: Array(32).fill(1),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  const digest = await operationDigest(operation);
  render(<ApprovalScreen pending={{ operation, digest: hex(digest) }} credentialId="AQ" submit={vi.fn()} />);
  fireEvent.click(screen.getByText("Technical details"));
  expect(await screen.findByText(hex(digest))).toBeVisible();
  expect(get).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(get).toHaveBeenCalledOnce());
  expect(get.mock.calls[0]?.[0].publicKey.challenge).toEqual(digest);
  cleanup();
});

it("sign-in never accepts an operation-sized challenge", async () => {
  const { signIn, encode } = await import("./passkey");
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  const fetchMock = vi.fn().mockResolvedValue({
    ok: true,
    json: async () => ({
      id: "server",
      publicKey: {
        challenge: encode(new Uint8Array(32).buffer),
        rpId: "owner.example.test",
        allowCredentials: [],
      },
    }),
  });
  vi.stubGlobal("fetch", fetchMock);
  await expect(signIn()).rejects.toThrow("48-byte");
  expect(fetchMock).toHaveBeenCalledOnce();
  vi.unstubAllGlobals();
});

it("uses the server sign-in challenge and sends the assertion with same-origin credentials", async () => {
  const { signIn, encode } = await import("./passkey");
  const challenge = new Uint8Array(48).fill(7);
  const get = vi.fn().mockResolvedValue(new Credential());
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { get } });
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        id: "server-id",
        publicKey: {
          challenge: encode(challenge.buffer),
          rpId: config.rpId,
          allowCredentials: [{ id: "AQ" }],
        },
      }),
    })
    .mockResolvedValueOnce({ ok: true, json: async () => ({ signed_in: true }) });
  vi.stubGlobal("fetch", fetchMock);
  await signIn();
  expect(get.mock.calls[0]?.[0].publicKey.challenge).toEqual(challenge);
  expect(get.mock.calls[0]?.[0].publicKey.userVerification).toBe("required");
  expect(fetchMock.mock.calls[1]?.[0]).toBe("/auth/finish");
  expect(fetchMock.mock.calls[1]?.[1].credentials).toBe("same-origin");
  expect(JSON.parse(fetchMock.mock.calls[1]?.[1].body).id).toBe("server-id");
  expect(localStorage.getItem("veg-public-credential-id")).toBe("AQ");
});

it.each(["Ed25519", "ECDSA"])(
  "binds the replacement proof to the actual %s key, candidate digest and batch",
  async (name) => {
    const { verifyReplacementProof, encode, decode } = await import("./passkey");
    const algorithm = name === "ECDSA" ? { name, namedCurve: "P-256" } : { name };
    const key = (await crypto.subtle.generateKey(algorithm, true, ["sign", "verify"])) as CryptoKeyPair;
    const jwk = await crypto.subtle.exportKey("jwk", key.publicKey);
    const candidate = {
      rp: config.rpId,
      origin: config.origin,
      credential: {
        cred_id: "AQ",
        cred: {
          type_: name === "ECDSA" ? "ES256" : "EDDSA",
          key:
            name === "ECDSA"
              ? {
                  EC_EC2: {
                    curve: "SECP256R1",
                    x: jwk.x || "",
                    y: jwk.y || "",
                  },
                }
              : { EC_OKP: { curve: "ED25519", x: jwk.x || "" } },
        },
      },
    };
    const candidateJSON = JSON.stringify(candidate);
    const credentialDigest = hex(
      new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(candidateJSON))),
    );
    const op = {
      kind: "rotate-owner",
      node: "batch",
      target: "fleet",
      parameters: { credential: credentialDigest, nodes: '["node-a"]' },
      id: Array(32).fill(3),
      expires: Math.floor(Date.now() / 1000) + 300,
    };
    const challenge = await operationDigest(op);
    const pending = { operation: op, digest: hex(challenge) };
    const client = new TextEncoder().encode(
      JSON.stringify({ type: "webauthn.get", origin: config.origin, challenge: encode(challenge.buffer) }),
    );
    const auth = new Uint8Array(37);
    auth.set(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(config.rpId))));
    auth[32] = 5;
    const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", client));
    const signed = new Uint8Array(69);
    signed.set(auth);
    signed.set(hash, 37);
    let signature = new Uint8Array(
      await crypto.subtle.sign(
        name === "ECDSA" ? { name, hash: "SHA-256" } : { name },
        key.privateKey,
        signed,
      ),
    );
    if (name === "ECDSA") {
      const integer = (part: Uint8Array) => {
        let bytes = Array.from(part);
        while (bytes[0] === 0 && bytes.length > 1) bytes.shift();
        if ((bytes[0] || 0) & 128) bytes = [0, ...bytes];
        return [2, bytes.length, ...bytes];
      };
      const body = [...integer(signature.slice(0, 32)), ...integer(signature.slice(32))];
      signature = Uint8Array.from([48, body.length, ...body]);
    }
    const assertion = {
      id: "AQ",
      rawId: "AQ",
      type: "public-key",
      clientExtensionResults: {},
      response: {
        clientDataJSON: encode(client.buffer),
        authenticatorData: encode(auth.buffer),
        signature: encode(signature.buffer),
        userHandle: null,
      },
    };
    await expect(verifyReplacementProof(candidateJSON, pending, assertion)).resolves.toBeUndefined();
    const swapped = structuredClone(candidate);
    if ("EC_EC2" in swapped.credential.cred.key)
      swapped.credential.cred.key.EC_EC2.x = encode(new Uint8Array(32).fill(3).buffer);
    else if ("EC_OKP" in swapped.credential.cred.key)
      swapped.credential.cred.key.EC_OKP.x = encode(new Uint8Array(32).fill(3).buffer);
    await expect(verifyReplacementProof(JSON.stringify(swapped), pending, assertion)).rejects.toThrow();
    // A malicious relay can recompute its digest too. The direct browser proof
    // still uses the real private key, so substituting a valid public key fails.
    const attacker = (await crypto.subtle.generateKey(algorithm, true, ["sign", "verify"])) as CryptoKeyPair;
    const attackerJwk = await crypto.subtle.exportKey("jwk", attacker.publicKey);
    const forged = structuredClone(candidate);
    if ("EC_EC2" in forged.credential.cred.key) {
      forged.credential.cred.key.EC_EC2.x = attackerJwk.x || "";
      forged.credential.cred.key.EC_EC2.y = attackerJwk.y || "";
    } else if ("EC_OKP" in forged.credential.cred.key)
      forged.credential.cred.key.EC_OKP.x = attackerJwk.x || "";
    const forgedJSON = JSON.stringify(forged);
    const forgedOp = {
      ...op,
      parameters: {
        ...op.parameters,
        credential: hex(
          new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(forgedJSON))),
        ),
      },
    };
    const forgedChallenge = await operationDigest(forgedOp);
    const forgedClient = new TextEncoder().encode(
      JSON.stringify({
        type: "webauthn.get",
        origin: config.origin,
        challenge: encode(forgedChallenge.buffer),
      }),
    );
    const forgedSigned = new Uint8Array(69);
    forgedSigned.set(auth);
    forgedSigned.set(new Uint8Array(await crypto.subtle.digest("SHA-256", forgedClient)), 37);
    let realSignature = new Uint8Array(
      await crypto.subtle.sign(
        name === "ECDSA" ? { name, hash: "SHA-256" } : { name },
        key.privateKey,
        forgedSigned,
      ),
    );
    if (name === "ECDSA") {
      const integer = (part: Uint8Array) => {
        let bytes = Array.from(part);
        while (bytes[0] === 0 && bytes.length > 1) bytes.shift();
        if ((bytes[0] || 0) & 128) bytes = [0, ...bytes];
        return [2, bytes.length, ...bytes];
      };
      const body = [...integer(realSignature.slice(0, 32)), ...integer(realSignature.slice(32))];
      realSignature = Uint8Array.from([48, body.length, ...body]);
    }
    await expect(
      verifyReplacementProof(
        forgedJSON,
        { operation: forgedOp, digest: hex(forgedChallenge) },
        {
          ...assertion,
          response: {
            ...assertion.response,
            clientDataJSON: encode(forgedClient.buffer),
            signature: encode(realSignature.buffer),
          },
        },
      ),
    ).rejects.toThrow();
    const wrongProof = {
      ...assertion,
      response: { ...assertion.response, signature: encode(new Uint8Array(64).buffer) },
    };
    await expect(verifyReplacementProof(candidateJSON, pending, wrongProof)).rejects.toThrow();
  },
);

it("verifies the exact candidate and proof produced by the node's WebAuthn adapter", async () => {
  const { readFileSync } = await import("node:fs");
  const { verifyReplacementProof } = await import("./passkey");
  const fixture = JSON.parse(
    readFileSync("../../crates/veg-common/fixtures/owner-rotation-v1.json", "utf8"),
  ) as {
    candidate_json: string;
    operation: Parameters<typeof operationDigest>[0];
    digest: string;
    assertion: Parameters<typeof verifyReplacementProof>[2];
  };
  const candidate = JSON.parse(fixture.candidate_json) as {
    rp: string;
    origin: string;
    credential: { cred: { key: { EC_OKP: { x: string } } } };
  };
  expect(typeof candidate.credential.cred.key.EC_OKP.x).toBe("string");
  vi.stubGlobal("location", { origin: candidate.origin, hostname: candidate.rp });
  const time = vi.spyOn(Date, "now").mockReturnValue((fixture.operation.expires - 300) * 1000);
  try {
    expect(hex(await operationDigest(fixture.operation))).toBe(fixture.digest);
    await expect(
      verifyReplacementProof(fixture.candidate_json, fixture, fixture.assertion),
    ).resolves.toBeUndefined();
  } finally {
    time.mockRestore();
  }
});
