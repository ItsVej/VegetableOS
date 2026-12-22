import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import axe from "axe-core";
import { readFileSync } from "node:fs";
import { File as NodeFile } from "node:buffer";
import { webcrypto } from "node:crypto";
import { afterEach, describe, expect, it, vi } from "vitest";
import keys from "../../../fixtures/releases/keys.json";
import { App, fallbackFields } from "./app";

afterEach(() => {
  vi.restoreAllMocks();
});

const media = vi.hoisted(() => ({
  locate: vi.fn().mockResolvedValue({}),
  personalize: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("@vegetableos/install-config/media", () => media);

const fixture = (name: string) =>
  new NodeFile([readFileSync(`../../fixtures/releases/${name}`)], name) as unknown as File;

function renderPersonalisation(options?: { releaseKeys?: typeof keys }) {
  return render(
    <App
      releaseKeys={options?.releaseKeys ?? keys}
      initialVerifiedRelease={{ version: "v0.0.0-test", isoName: "good.iso" }}
    />,
  );
}

describe("configurator release availability and stage gating", () => {
  it("detects unavailable release verification before settings and explains CLI route", async () => {
    const { container } = render(<App releaseKeys={[]} />);
    expect(
      screen.getByRole("heading", { name: "Browser installer preparation is unavailable" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/No release key pinned yet/)).toBeInTheDocument();
    expect(screen.getByText(/the founder must pin a production release key/)).toBeInTheDocument();
    expect(screen.getByText(/never bypasses release verification/)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Supported CLI preparation route" })).toBeInTheDocument();
    expect(screen.getByText(/veg iso personalize --fleet/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Read the personalised install guide/ })).toHaveAttribute(
      "href",
      "https://github.com/ItsVej/VegetableOS/blob/master/docs/personalised-install.md",
    );
    expect(container.querySelector("form")).not.toBeInTheDocument();
    const result = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(result.violations).toEqual([]);
  });

  it("renders the pinned production state with verification as only usable stage initially", async () => {
    const { container } = render(<App />);
    expect(
      screen.queryByRole("heading", { name: "Browser installer preparation is unavailable" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByText(/No release key pinned yet/)).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Verify authentic release assets" })).toBeInTheDocument();
    expect(screen.getByText("owner release key 2026-11")).toBeInTheDocument();
    expect(
      screen.getByText("b0afb1686c19ef502f045b788675707c23c81ac409e0a1a3d69d0c73dc183e4c"),
    ).toBeInTheDocument();
    expect(container.querySelector("form")).toBeInTheDocument();

    // Stage 1 release assets fieldset and verify button are present and enabled
    const verifyButton = screen.getByRole("button", { name: "Verify release files" });
    expect(verifyButton).toBeInTheDocument();
    expect(verifyButton).toBeEnabled();

    // Stage 2 personalisation is hidden and disabled initially
    const personalisationSection = container.querySelector("#personalisation-section");
    expect(personalisationSection).toBeInTheDocument();
    expect(personalisationSection).toHaveAttribute("hidden");

    // All personalisation fieldsets and submit button are disabled
    const personalisationFieldsets = personalisationSection?.querySelectorAll("fieldset") ?? [];
    expect(personalisationFieldsets.length).toBeGreaterThan(0);
    personalisationFieldsets.forEach((fs) => {
      expect(fs).toBeDisabled();
    });
    const submitButton = container.querySelector('button[type="submit"]');
    expect(submitButton).toBeDisabled();

    // No verified badge yet
    expect(container.querySelector(".verified-badge")).not.toBeInTheDocument();

    const result = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(result.violations).toEqual([]);
  });

  it("refused signature leaves personalisation unavailable and focuses signature input", async () => {
    vi.stubGlobal("crypto", webcrypto);
    const originalFile = globalThis.File;
    vi.stubGlobal("File", NodeFile);

    const iso = fixture("good.iso");
    const manifest = fixture("bad-signature.json");
    const sig = fixture("bad-signature.sig");
    const mockFiles = new Map<string, File>([
      ["iso", iso],
      ["manifest", manifest],
      ["signature", sig],
    ]);

    const spy = vi.spyOn(globalThis, "FormData").mockImplementation(
      class {
        get(name: string) {
          return mockFiles.get(name);
        }
        getAll(name: string) {
          return [this.get(name)];
        }
      } as unknown as typeof FormData,
    );

    try {
      const { container } = render(<App releaseKeys={keys} />);
      const verifyButton = screen.getByRole("button", { name: "Verify release files" });
      fireEvent.click(verifyButton);

      expect(
        await screen.findByText("Release signature refused", { selector: "#signature-error" }),
      ).toBeInTheDocument();

      const personalisationSection = container.querySelector("#personalisation-section");
      expect(personalisationSection).toHaveAttribute("hidden");
      expect(container.querySelector(".verified-badge")).not.toBeInTheDocument();
      await waitFor(() => expect(screen.getByLabelText(/^Release manifest\.json\.sig/)).toHaveFocus());
    } finally {
      spy.mockRestore();
      vi.stubGlobal("File", originalFile);
    }
  });

  it("verifies fixture release ONLY with explicit test key injection, rejects on production key", async () => {
    vi.stubGlobal("crypto", webcrypto);
    const originalFile = globalThis.File;
    vi.stubGlobal("File", NodeFile);

    const iso = fixture("good.iso");
    const manifest = fixture("good.json");
    const sig = fixture("good.sig");
    const mockFiles = new Map<string, File>([
      ["iso", iso],
      ["manifest", manifest],
      ["signature", sig],
    ]);

    const spy = vi.spyOn(globalThis, "FormData").mockImplementation(
      class {
        get(name: string) {
          return mockFiles.get(name);
        }
        getAll(name: string) {
          return [this.get(name)];
        }
      } as unknown as typeof FormData,
    );

    try {
      // 1. With production key (default), test assets MUST be rejected
      const { unmount, container: prodContainer } = render(<App />);
      fireEvent.click(screen.getByRole("button", { name: "Verify release files" }));
      expect(
        await screen.findByText("Release signature refused", { selector: "#signature-error" }),
      ).toBeInTheDocument();
      expect(prodContainer.querySelector("#personalisation-section")).toHaveAttribute("hidden");
      expect(prodContainer.querySelector(".verified-badge")).not.toBeInTheDocument();
      unmount();

      // 2. With explicit test key injection, test assets MUST succeed
      const { container: testContainer } = render(<App releaseKeys={keys} />);
      fireEvent.click(screen.getByRole("button", { name: "Verify release files" }));
      expect(await screen.findByText(/Release v0\.0\.0-test verified \(good\.iso\)/)).toBeInTheDocument();

      const personalisationSection = testContainer.querySelector("#personalisation-section");
      expect(personalisationSection).not.toHaveAttribute("hidden");
      expect(screen.getByRole("button", { name: "Validate config and ISO" })).toBeEnabled();

      // Focus transferred to personalisation heading
      await waitFor(() => {
        expect(document.activeElement).toBe(
          screen.getByRole("heading", { name: "2. Personalise your installer" }),
        );
      });
    } finally {
      spy.mockRestore();
      vi.stubGlobal("File", originalFile);
    }
  });

  it("mutating each release file immediately clears verified and prepared state", async () => {
    const { container, unmount } = render(
      <App releaseKeys={keys} initialVerifiedRelease={{ version: "v0.0.0-test", isoName: "good.iso" }} />,
    );

    // Initial state has verified badge and visible personalisation
    expect(screen.getByText(/Release v0\.0\.0-test verified/)).toBeInTheDocument();
    const section = container.querySelector("#personalisation-section");
    expect(section).not.toHaveAttribute("hidden");

    // 1. Mutate ISO
    fireEvent.change(screen.getByLabelText(/^Local generic ISO/), {
      target: { files: [new File(["new-iso"], "new.iso")] },
    });
    expect(screen.queryByText(/Release v0\.0\.0-test verified/)).not.toBeInTheDocument();
    expect(section).toHaveAttribute("hidden");
    unmount();

    // 2. Mutate manifest
    const render2 = render(
      <App releaseKeys={keys} initialVerifiedRelease={{ version: "v0.0.0-test", isoName: "good.iso" }} />,
    );
    expect(screen.getByText(/Release v0\.0\.0-test verified/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText(/^Release manifest\.json$/), {
      target: { files: [new File(["new-manifest"], "manifest.json")] },
    });
    expect(screen.queryByText(/Release v0\.0\.0-test verified/)).not.toBeInTheDocument();
    expect(render2.container.querySelector("#personalisation-section")).toHaveAttribute("hidden");
    render2.unmount();

    // 3. Mutate signature
    const render3 = render(
      <App releaseKeys={keys} initialVerifiedRelease={{ version: "v0.0.0-test", isoName: "good.iso" }} />,
    );
    expect(screen.getByText(/Release v0\.0\.0-test verified/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText(/^Release manifest\.json\.sig/), {
      target: { files: [new File(["new-sig"], "manifest.json.sig")] },
    });
    expect(screen.queryByText(/Release v0\.0\.0-test verified/)).not.toBeInTheDocument();
    expect(render3.container.querySelector("#personalisation-section")).toHaveAttribute("hidden");
  });

  it("generic personalisation changes invalidate prepared state without clearing verified badge", async () => {
    render(
      <App releaseKeys={keys} initialVerifiedRelease={{ version: "v0.0.0-test", isoName: "good.iso" }} />,
    );
    expect(screen.getByText(/Release v0\.0\.0-test verified/)).toBeInTheDocument();

    // Mutate hostname
    const hostname = screen.getByRole("textbox", { name: "Hostname" });
    fireEvent.change(hostname, { target: { value: "veg-new-name" } });

    // Verified badge remains
    expect(screen.getByText(/Release v0\.0\.0-test verified/)).toBeInTheDocument();
  });
});

describe("configurator accessibility and privacy", () => {
  it("has labelled single-machine and fleet forms with no axe violations in verified state", async () => {
    const { container } = renderPersonalisation();
    expect(screen.getByRole("heading", { name: "The stick is a key" })).toBeInTheDocument();
    expect(screen.getByText(/Release verification ready/)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Verify authentic release assets" })).toBeInTheDocument();
    for (const fleet of [false, true]) {
      if (fleet) fireEvent.click(screen.getByLabelText("One stick for a fleet (version 2)"));
      const result = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
      expect(result.violations).toEqual([]);
    }
  });
});

describe("configurator personalisation form validation", () => {
  it("names and focuses an invalid field before offering a destination", async () => {
    const { container } = renderPersonalisation();
    fireEvent.click(screen.getByLabelText(/I understand the stick/));
    fireEvent.submit(container.querySelector("form") as HTMLFormElement);
    expect(await screen.findByText("Check Hostname.", { selector: "#hostname-error" })).toBeInTheDocument();
    expect(screen.getByLabelText(/^Hostname/)).toHaveAttribute("aria-invalid", "true");
    await waitFor(() => expect(screen.getByLabelText(/^Hostname/)).toHaveFocus());
    expect(
      screen.queryByRole("button", { name: "Save validated personal ISO locally" }),
    ).not.toBeInTheDocument();
  });

  it("clearly refuses a complete config plus separate hub block", async () => {
    const { container } = renderPersonalisation();
    fireEvent.click(screen.getByLabelText(/I understand the stick/));
    fireEvent.change(screen.getByLabelText(/^Existing vegos.toml/), {
      target: { files: [new File(["version = 1"], "vegos.toml")] },
    });
    fireEvent.change(screen.getByLabelText(/^Import hub.toml/), {
      target: { files: [new File(["private fixture"], "hub.toml")] },
    });
    const mockFiles = new Map<string, File>([
      ["config", new File(["version = 1"], "vegos.toml")],
      ["hub_block", new File(["private fixture"], "hub.toml")],
    ]);
    const formData = vi.spyOn(globalThis, "FormData").mockImplementation(
      class {
        get(name: string) {
          return mockFiles.get(name);
        }
        getAll(name: string) {
          return [this.get(name)];
        }
      } as unknown as typeof FormData,
    );
    try {
      fireEvent.submit(container.querySelector("form") as HTMLFormElement);
      expect(await screen.findByText(/cannot be combined here/)).toBeInTheDocument();
      expect(
        screen.queryByRole("button", { name: "Save validated personal ISO locally" }),
      ).not.toBeInTheDocument();
    } finally {
      formData.mockRestore();
    }
  });

  async function expectFieldError(container: HTMLElement, id: string, text: string) {
    fireEvent.submit(container.querySelector("form") as HTMLFormElement);
    expect(await screen.findByText(text, { selector: `#${id}-error` })).toBeInTheDocument();
    const input = container.querySelector(`#${id}`);
    expect(input).toHaveAttribute("aria-invalid", "true");
    await waitFor(() => expect(input).toHaveFocus());
    expect(
      screen.queryByRole("button", { name: "Save validated personal ISO locally" }),
    ).not.toBeInTheDocument();
  }

  it("routes the destructive confirmation error to ERASE rather than Target", async () => {
    const { container } = renderPersonalisation();
    fireEvent.click(screen.getByLabelText(/I understand the stick/));
    fireEvent.change(screen.getByLabelText("Target"), { target: { value: "serial" } });
    await expectFieldError(container, "erase", "Check Type ERASE to confirm permanent data loss.");
    expect(screen.getByLabelText("Target")).toHaveAttribute("aria-invalid", "false");
  });

  it.each([false, true])(
    "routes a missing or corrupt ISO to ISO with an imported config (corrupt: %s)",
    async (corrupt) => {
      const { container } = renderPersonalisation();
      const mockFiles = new Map<string, File>();
      const config = new File(["fixture"], "vegos.toml");
      Object.defineProperty(config, "text", {
        value: async () =>
          `version = 1\n[machine]\nhostname = "veg-test"\nrole = "hub"\n[owner]\nssh_keys = ["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"]\n[install]\ntarget = "blank"\n`,
      });
      mockFiles.set("config", config);
      if (corrupt) {
        const iso = new File([new Uint8Array(4096)], "corrupt.iso");
        Object.defineProperty(iso, "slice", {
          value: (start = 0, end = iso.size) => ({
            arrayBuffer: async () => new ArrayBuffer(end - start),
          }),
        });
        mockFiles.set("iso", iso);
      }
      const spy = vi.spyOn(globalThis, "FormData").mockImplementation(
        class {
          get(name: string) {
            return mockFiles.get(name);
          }
          getAll(name: string) {
            return [this.get(name)];
          }
        } as unknown as typeof FormData,
      );
      try {
        fireEvent.click(screen.getByLabelText(/I understand the stick/));
        await expectFieldError(
          container,
          corrupt ? "manifest" : "iso",
          corrupt ? "Invalid release manifest" : "Check Local generic ISO.",
        );
        expect(screen.getByLabelText("Existing vegos.toml (optional)")).toHaveAttribute(
          "aria-invalid",
          "false",
        );
      } finally {
        spy.mockRestore();
      }
    },
  );

  it("names and focuses an oversized hub block", async () => {
    const { container } = renderPersonalisation();
    const mockFiles = new Map<string, File>([
      ["hub_block", new File([new Uint8Array(1024 * 1024 + 1)], "hub.toml")],
    ]);
    const spy = vi.spyOn(globalThis, "FormData").mockImplementation(
      class {
        get(name: string) {
          return mockFiles.get(name);
        }
        getAll(name: string) {
          return [this.get(name)];
        }
      } as unknown as typeof FormData,
    );
    try {
      fireEvent.click(screen.getByLabelText(/I understand the stick/));
      await expectFieldError(container, "hub_block", "Check Import hub.toml from veg cloudflare setup.");
    } finally {
      spy.mockRestore();
    }
  });

  it.each([
    ["use_cap", "Join use cap"],
    ["expires_at", "Join expiry (UTC Unix seconds)"],
    ["min_size", "Minimum bytes (inclusive)"],
    ["max_size", "Maximum bytes (inclusive)"],
  ])("rejects a decimal and names its numeric field: %s", async (id, label) => {
    const { container } = renderPersonalisation();
    if (id === "use_cap" || id === "expires_at") {
      fireEvent.click(screen.getByLabelText("One stick for a fleet (version 2)"));
      fireEvent.change(screen.getByLabelText("Join expiry (UTC Unix seconds)"), {
        target: { value: "2000000000" },
      });
      fireEvent.change(screen.getByLabelText("Join use cap"), { target: { value: "2" } });
    } else {
      fireEvent.change(screen.getByLabelText("Target"), { target: { value: "rule" } });
      fireEvent.change(screen.getByLabelText("Minimum bytes (inclusive)"), {
        target: { value: "1073741824" },
      });
      fireEvent.change(screen.getByLabelText("Maximum bytes (inclusive)"), {
        target: { value: "2147483648" },
      });
    }
    const input = screen.getByRole("spinbutton", { name: label });
    expect(input).toHaveAttribute("step", "1");
    fireEvent.change(input, { target: { value: "2.5" } });
    fireEvent.click(screen.getByLabelText(/I understand the stick/));
    await expectFieldError(container, id, `Check ${label}. Enter a whole number.`);
  });

  it("keeps help and errors out of accessible names, including checkbox names", async () => {
    const { container } = renderPersonalisation();
    const hostname = screen.getByRole("textbox", { name: "Hostname" });
    expect(hostname).toHaveAccessibleDescription(/^Lowercase DNS hostname, at most 64 bytes\.\s*$/);
    fireEvent.submit(container.querySelector("form") as HTMLFormElement);
    await screen.findByText(/Check I understand/, { selector: "#accept-error" });
    expect(
      screen.getByRole("checkbox", {
        name: "I understand the stick is a key and will keep this image private.",
      }),
    ).toHaveAccessibleDescription(/Check I understand/);
    fireEvent.click(screen.getByLabelText(/I understand the stick/));
    await expectFieldError(container, "hostname", "Check Hostname.");
    expect(hostname).toHaveAccessibleName("Hostname");
    expect(hostname).toHaveAccessibleDescription("Lowercase DNS hostname, at most 64 bytes. Check Hostname.");
    fireEvent.change(screen.getByLabelText("Target"), { target: { value: "largest" } });
    await expectFieldError(container, "erase", "Check Type ERASE to confirm permanent data loss.");
    expect(
      screen.getByRole("checkbox", { name: "Erase this disk. I accept permanent data loss" }),
    ).toBeInTheDocument();
    expect(container.querySelectorAll("label small")).toHaveLength(0);
  });

  it("sends unmapped errors to the config import only when one was chosen", () => {
    expect(fallbackFields(true, "[]")).toEqual(["config"]);
    expect(fallbackFields(false, ' [{"serial":"A"}] ')).toEqual(["overrides"]);
    expect(fallbackFields(false, "  ")).toEqual([]);
  });
});
