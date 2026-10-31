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

it("exposes assertions only through the approval screen with a browser-computed digest", async () => {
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
    "src/lib/passkey.ts",
  ]);
  const get = vi.fn().mockResolvedValue(new Credential());
  const create = vi.fn().mockResolvedValue(null);
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { get, create } });
  render(<Authentication credentialId="AQ" setCredentialId={vi.fn()} />);
  expect(screen.queryByRole("button", { name: /sign in/i })).toBeNull();
  fireEvent.change(screen.getByLabelText(/registration options/), {
    target: { value: JSON.stringify({ publicKey: { challenge: btoa("\0".repeat(32)), rpId: config.rpId } }) },
  });
  fireEvent.click(screen.getByRole("button", { name: "Register passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("RP mismatch");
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
  expect(await screen.findByText(hex(digest))).toBeVisible();
  expect(get).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(get).toHaveBeenCalledOnce());
  expect(get.mock.calls[0]?.[0].publicKey.challenge).toEqual(digest);
  cleanup();
});
