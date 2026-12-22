import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import keys from "../../../fixtures/releases/keys.json";
import { App } from "./app";

vi.mock("./release", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./release")>()),
  verifyRelease: async () => "v-test",
}));
vi.mock("@vegetableos/install-config", () => ({ configPartition: async () => new Uint8Array(1) }));
vi.mock("@vegetableos/install-config/media", () => ({
  locate: async () => 0,
  personalize: vi.fn(async () => undefined),
}));
afterEach(() => vi.restoreAllMocks());
async function prepare() {
  const { container } = render(
    <App releaseKeys={keys} initialVerifiedRelease={{ version: "v-test", isoName: "generic.iso" }} />,
  );
  const data = new FormData();
  data.set("config", new File(["fake config"], "config.toml"));
  data.set("manifest", new File(["fixture"], "manifest.json"));
  data.set("signature", new File(["fixture"], "manifest.json.sig"));
  data.set("iso", new File(["fake iso"], "generic.iso"));
  // jsdom does not transfer synthetic input.files into FormData or implement File.text.
  const config = data.get("config") as File;
  Object.defineProperty(config, "text", { value: async () => "fake config" });
  vi.spyOn(globalThis, "FormData").mockImplementation(
    class {
      get(name: string) {
        return data.get(name);
      }
      getAll(name: string) {
        return [this.get(name)];
      }
    } as unknown as typeof FormData,
  );
  fireEvent.click(screen.getByLabelText(/I understand the stick/));
  fireEvent.submit(container.querySelector("form") as HTMLFormElement);
  return await screen.findByRole("button", { name: "Save validated personal ISO locally" });
}
it("validates before a fresh save gesture and distinguishes dialog cancellation", async () => {
  const picker = vi.fn(async () => {
    throw new DOMException("cancel", "AbortError");
  });
  Object.defineProperty(window, "showSaveFilePicker", { configurable: true, value: picker });
  const save = await prepare();
  expect(picker).not.toHaveBeenCalled();
  fireEvent.click(save);
  expect(await screen.findByText("Save cancelled.")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toBeEmptyDOMElement();
});
it("refuses a nonempty destination without creating a writable stream", async () => {
  const createWritable = vi.fn();
  Object.defineProperty(window, "showSaveFilePicker", {
    configurable: true,
    value: async () => ({ getFile: async () => new File(["existing"], "existing.iso"), createWritable }),
  });
  fireEvent.click(await prepare());
  await waitFor(() =>
    expect(screen.getByRole("alert")).toHaveTextContent("destination already contains data"),
  );
  expect(createWritable).not.toHaveBeenCalled();
});
