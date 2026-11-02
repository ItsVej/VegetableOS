import { fireEvent, render, screen } from "@testing-library/react";
import axe from "axe-core";
import { describe, expect, it, vi } from "vitest";
import { App, fallbackFields } from "./app";

describe("configurator accessibility and privacy", () => {
  it("has labelled single-machine and fleet forms with no axe violations", async () => {
    const { container } = render(<App />);
    expect(screen.getByRole("heading", { name: "The stick is a key" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Open latest release/ })).toHaveAttribute(
      "href",
      "https://github.com/ItsVej/VegetableOS/releases/latest",
    );
    for (const fleet of [false, true]) {
      if (fleet) fireEvent.click(screen.getByLabelText("One stick for a fleet (version 2)"));
      const result = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
      expect(result.violations).toEqual([]);
    }
  });
});

it("names and focuses an invalid field before offering a destination", async () => {
  const { container } = render(<App />);
  fireEvent.click(screen.getByLabelText(/I understand the stick/));
  fireEvent.submit(container.querySelector("form") as HTMLFormElement);
  expect(await screen.findByText("Check Hostname.", { selector: "#hostname-error" })).toBeInTheDocument();
  expect(screen.getByLabelText(/^Hostname/)).toHaveAttribute("aria-invalid", "true");
  await new Promise((resolve) => requestAnimationFrame(resolve));
  expect(screen.getByLabelText(/^Hostname/)).toHaveFocus();
  expect(
    screen.queryByRole("button", { name: "Save validated personal ISO locally" }),
  ).not.toBeInTheDocument();
});
it("clearly refuses a complete config plus separate hub block", async () => {
  const { container } = render(<App />);
  fireEvent.click(screen.getByLabelText(/I understand the stick/));
  fireEvent.change(screen.getByLabelText(/^Existing vegos.toml/), {
    target: { files: [new File(["version = 1"], "vegos.toml")] },
  });
  fireEvent.change(screen.getByLabelText(/^Import hub.toml/), {
    target: { files: [new File(["private fixture"], "hub.toml")] },
  });
  const data = new FormData();
  data.set("config", new File(["version = 1"], "vegos.toml"));
  data.set("hub_block", new File(["private fixture"], "hub.toml"));
  const formData = vi.spyOn(globalThis, "FormData").mockImplementation(
    class {
      get(name: string) {
        return data.get(name);
      }
    } as unknown as typeof FormData,
  );
  fireEvent.submit(container.querySelector("form") as HTMLFormElement);
  expect(await screen.findByText(/cannot be combined here/)).toBeInTheDocument();
  formData.mockRestore();
  expect(
    screen.queryByRole("button", { name: "Save validated personal ISO locally" }),
  ).not.toBeInTheDocument();
});

async function expectFieldError(container: HTMLElement, id: string, text: string) {
  fireEvent.submit(container.querySelector("form") as HTMLFormElement);
  expect(await screen.findByText(text, { selector: `#${id}-error` })).toBeInTheDocument();
  const input = container.querySelector(`#${id}`);
  expect(input).toHaveAttribute("aria-invalid", "true");
  await new Promise((resolve) => requestAnimationFrame(resolve));
  expect(input).toHaveFocus();
  expect(
    screen.queryByRole("button", { name: "Save validated personal ISO locally" }),
  ).not.toBeInTheDocument();
}

it("routes the destructive confirmation error to ERASE rather than Target", async () => {
  const { container } = render(<App />);
  fireEvent.click(screen.getByLabelText(/I understand the stick/));
  fireEvent.change(screen.getByLabelText("Target"), { target: { value: "serial" } });
  await expectFieldError(container, "erase", "Check Type ERASE to confirm permanent data loss.");
  expect(screen.getByLabelText("Target")).toHaveAttribute("aria-invalid", "false");
});

it.each([false, true])(
  "routes a missing or corrupt ISO to ISO with an imported config (corrupt: %s)",
  async (corrupt) => {
    const { container } = render(<App />);
    const data = new FormData();
    const config = new File(["fixture"], "vegos.toml");
    Object.defineProperty(config, "text", {
      value: async () => `version = 1
[machine]
hostname = "veg-test"
role = "hub"
[owner]
ssh_keys = ["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"]
[install]
target = "blank"
`,
    });
    data.set("config", config);
    if (corrupt) {
      const iso = new File([new Uint8Array(4096)], "corrupt.iso");
      // jsdom lacks Blob.arrayBuffer; supply zeroed bytes for real GPT rejection.
      Object.defineProperty(iso, "slice", {
        value: (start = 0, end = iso.size) => ({
          arrayBuffer: async () => new ArrayBuffer(end - start),
        }),
      });
      data.set("iso", iso);
    }
    const spy = vi.spyOn(globalThis, "FormData").mockImplementation(
      class {
        get(name: string) {
          return data.get(name);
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
  const { container } = render(<App />);
  const data = new FormData();
  data.set("hub_block", new File([new Uint8Array(1024 * 1024 + 1)], "hub.toml"));
  const spy = vi.spyOn(globalThis, "FormData").mockImplementation(
    class {
      get(name: string) {
        return data.get(name);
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
  const { container } = render(<App />);
  if (id === "use_cap" || id === "expires_at") {
    fireEvent.click(screen.getByLabelText("One stick for a fleet (version 2)"));
    fireEvent.change(screen.getByLabelText("Join expiry (UTC Unix seconds)"), {
      target: { value: "2000000000" },
    });
    fireEvent.change(screen.getByLabelText("Join use cap"), { target: { value: "2" } });
  } else {
    fireEvent.change(screen.getByLabelText("Target"), { target: { value: "rule" } });
    fireEvent.change(screen.getByLabelText("Minimum bytes (inclusive)"), { target: { value: "1073741824" } });
    fireEvent.change(screen.getByLabelText("Maximum bytes (inclusive)"), { target: { value: "2147483648" } });
  }
  const input = screen.getByRole("spinbutton", { name: label });
  expect(input).toHaveAttribute("step", "1");
  fireEvent.change(input, { target: { value: "2.5" } });
  fireEvent.click(screen.getByLabelText(/I understand the stick/));
  await expectFieldError(container, id, `Check ${label}. Enter a whole number.`);
});

it("keeps help and errors out of accessible names, including checkbox names", async () => {
  const { container } = render(<App />);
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
