import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Authentication } from "./authentication";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("allowlists registration fields and drops pasted extensions at every level", async () => {
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  const create = vi.fn().mockResolvedValue(null);
  const get = vi.fn();
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { create, get } });
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  const extra = { extensions: { largeBlob: { support: "required" }, credBlob: "AQ" }, unknown: true };
  fireEvent.change(screen.getByLabelText(/registration options/), {
    target: {
      value: JSON.stringify({
        publicKey: {
          ...extra,
          challenge: "AQ",
          rp: { ...extra, id: "owner.example.test", name: "Owner" },
          user: { ...extra, id: "Ag", name: "owner", displayName: "Owner" },
          pubKeyCredParams: [{ ...extra, type: "public-key", alg: -7 }],
          authenticatorSelection: { ...extra, userVerification: "discouraged", residentKey: "required" },
          excludeCredentials: [{ ...extra, type: "public-key", id: "Aw" }],
          timeout: 1,
          attestation: "direct",
        },
      }),
    },
  });
  fireEvent.click(screen.getByRole("button", { name: "Register passkey" }));
  await waitFor(() => expect(create).toHaveBeenCalledOnce());
  expect(create).toHaveBeenCalledWith({
    publicKey: {
      challenge: new Uint8Array([1]),
      rp: { id: "owner.example.test", name: "Owner" },
      user: { id: new Uint8Array([2]), name: "owner", displayName: "Owner" },
      pubKeyCredParams: [{ type: "public-key", alg: -7 }],
      timeout: 60000,
      attestation: "none",
      authenticatorSelection: {
        authenticatorAttachment: undefined,
        residentKey: "required",
        requireResidentKey: undefined,
        userVerification: "required",
      },
      excludeCredentials: [{ type: "public-key", id: new Uint8Array([3]) }],
    },
  });
  expect(get).not.toHaveBeenCalled();
});
