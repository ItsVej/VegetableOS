import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import * as passkey from "@/lib/passkey";
import { ConsoleRegistration } from "./console-registration";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("renders progressive coached recovery instructions with route choice and domain info", () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  render(<ConsoleRegistration credentialId="" setCredentialId={vi.fn()} />);

  expect(screen.getByRole("heading", { name: "Root console passkey recovery" })).toBeInTheDocument();
  expect(screen.getByText("Step 1: Start ceremony on hub root console")).toBeInTheDocument();
  expect(screen.getByText("Step 2: Import registration options")).toBeInTheDocument();
  expect(screen.getByText("Step 3: Create passkey on this device")).toBeInTheDocument();
  expect(screen.getByText(/120-second timeout/i)).toBeInTheDocument();

  // Route A (SSH) is default recommended route
  expect(
    screen.getByText("veg owner register-start hub.example.com https://hub.example.com"),
  ).toBeInTheDocument();

  // Switch to Route B (Physical console)
  fireEvent.click(screen.getByRole("button", { name: /Route B: Physical hub console/ }));
  expect(screen.getByText(/veg-node approve register-start/)).toBeInTheDocument();
  expect(screen.getByText("Route B Prerequisite Check: Physical hub console")).toBeInTheDocument();
  expect(screen.getByText(/Requires that a console password was explicitly configured/)).toBeInTheDocument();
});

it("handles options parsing, passkey creation, and response export with exact path guidance", async () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  const setCredentialId = vi.fn();

  const mockCred = { id: "test-credential-id" } as unknown as Credential;
  vi.spyOn(passkey, "createOwnerCredential").mockResolvedValue(mockCred);
  vi.spyOn(passkey, "credentialJSON").mockReturnValue({
    id: "test-credential-id",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", attestationObject: "AQ", transports: [] },
  });

  render(<ConsoleRegistration credentialId="" setCredentialId={setCredentialId} />);

  const options = {
    publicKey: {
      challenge: "AQ",
      rp: { id: "hub.example.com", name: "VegetableOS" },
      user: { id: "AQ", name: "owner", displayName: "Owner" },
      pubKeyCredParams: [{ type: "public-key", alg: -7 }],
    },
  };

  const textarea = screen.getByPlaceholderText('{"publicKey": { ... }}');
  fireEvent.change(textarea, { target: { value: JSON.stringify(options) } });

  const registerBtn = screen.getByRole("button", { name: "Register passkey" });
  expect(registerBtn).not.toBeDisabled();
  fireEvent.click(registerBtn);

  await waitFor(() => {
    expect(setCredentialId).toHaveBeenCalledWith("test-credential-id");
  });

  expect(await screen.findByText("Step 4: Save response & finish on hub")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Download registration.json" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Copy JSON" })).toBeInTheDocument();

  // Route A shows exact terminal drag-and-drop path instructions
  expect(screen.getByText("veg owner register-finish ~/Downloads/registration.json")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Copy command prefix" })).toBeInTheDocument();

  // Switch to Route B shows physical command
  fireEvent.click(screen.getByRole("button", { name: /Route B: Physical hub console/ }));
  expect(screen.getByText("veg-node approve register-finish registration.json")).toBeInTheDocument();
});

it("handles options file upload", async () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  render(<ConsoleRegistration credentialId="" setCredentialId={vi.fn()} />);

  const fileInput = screen.getByLabelText("Upload options file");
  const options = {
    publicKey: {
      challenge: "AQ",
      rp: { id: "hub.example.com", name: "VegetableOS" },
    },
  };
  const file = new File([JSON.stringify(options)], "options.json", { type: "application/json" });

  fireEvent.change(fileInput, { target: { files: [file] } });

  await waitFor(() => {
    expect(screen.getByDisplayValue(JSON.stringify(options))).toBeInTheDocument();
  });
  expect(screen.getByText("Loaded options.json")).toBeInTheDocument();
});

it("shows error on malformed options JSON", async () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  render(<ConsoleRegistration credentialId="" setCredentialId={vi.fn()} />);

  const textarea = screen.getByPlaceholderText('{"publicKey": { ... }}');
  fireEvent.change(textarea, { target: { value: "not-json" } });

  const registerBtn = screen.getByRole("button", { name: "Register passkey" });
  fireEvent.click(registerBtn);

  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent(/SyntaxError|Unexpected token/i);
  expect(textarea).toHaveAttribute("aria-invalid", "true");
  expect(textarea).toHaveAttribute("aria-describedby", "options-error");
  expect(document.activeElement).toBe(textarea);
  expect(textarea).toHaveValue("not-json");
});

it("rejects mismatched RP ID and preserves entered options", async () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  render(<ConsoleRegistration credentialId="" setCredentialId={vi.fn()} />);

  const options = {
    publicKey: {
      challenge: "AQ",
      rp: { id: "attacker.com", name: "VegetableOS" },
    },
  };

  const textarea = screen.getByPlaceholderText('{"publicKey": { ... }}');
  fireEvent.change(textarea, { target: { value: JSON.stringify(options) } });

  fireEvent.click(screen.getByRole("button", { name: "Register passkey" }));

  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Options RP ID (attacker.com) does not match current host (hub.example.com)",
  );
  expect(textarea).toHaveValue(JSON.stringify(options));
});

it("rejects file upload greater than 64 KB and sets aria-invalid", () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  render(<ConsoleRegistration credentialId="" setCredentialId={vi.fn()} />);

  const fileInput = screen.getByLabelText("Upload options file");
  const hugeData = new Uint8Array(70000);
  const file = new File([hugeData], "huge.json", { type: "application/json" });

  fireEvent.change(fileInput, { target: { files: [file] } });

  expect(screen.getByText(/maximum 64 KB/i)).toBeInTheDocument();
  expect(fileInput).toHaveAttribute("aria-invalid", "true");
  expect(fileInput).toHaveAttribute("aria-describedby", "file-error");
});

it("handles passkey cancellation cleanly and displays timeout advice", async () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  const notAllowed = new Error("The operation was aborted");
  notAllowed.name = "NotAllowedError";
  vi.spyOn(passkey, "createOwnerCredential").mockRejectedValue(notAllowed);

  render(<ConsoleRegistration credentialId="" setCredentialId={vi.fn()} />);

  const options = {
    publicKey: {
      challenge: "AQ",
      rp: { id: "hub.example.com", name: "VegetableOS" },
    },
  };

  const textarea = screen.getByPlaceholderText('{"publicKey": { ... }}');
  fireEvent.change(textarea, { target: { value: JSON.stringify(options) } });

  fireEvent.click(screen.getByRole("button", { name: "Register passkey" }));

  expect(await screen.findByRole("alert")).toHaveTextContent(
    /Passkey creation was cancelled or timed out\. Re-run register-start/i,
  );
  expect(textarea).toHaveValue(JSON.stringify(options));
});

it("displays copyable veg owner commands and clear bootstrap distinction", () => {
  vi.stubGlobal("location", { origin: "https://hub.example.com", hostname: "hub.example.com" });
  render(<ConsoleRegistration credentialId="" setCredentialId={vi.fn()} />);

  expect(
    screen.getByText("veg owner register-start hub.example.com https://hub.example.com"),
  ).toBeInTheDocument();
  expect(screen.getByText(/First setup only vs. recovery of existing owner/i)).toBeInTheDocument();
  expect(screen.getByText(/Preparation before starting the 120-second timer/i)).toBeInTheDocument();
});
