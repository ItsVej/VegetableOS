import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRouter, RouterProvider } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { routerSearch } from "@/lib/router-search";
import { toHex } from "@/lib/terminal";
import { routeTree } from "@/routeTree.gen";

const xterm = vi.hoisted(() => {
  type Listener<T> = (value: T) => void;
  class FakeTerminal {
    static instances: FakeTerminal[] = [];
    cols = 80;
    rows = 24;
    written: Uint8Array[] = [];
    disposed = false;
    options: unknown;
    data: Listener<string>[] = [];
    resizes: Listener<{ cols: number; rows: number }>[] = [];
    constructor(options: unknown) {
      this.options = options;
      FakeTerminal.instances.push(this);
    }
    loadAddon() {}
    open() {}
    focus() {}
    attachCustomKeyEventHandler() {}
    clearTextureAtlas() {}
    resize(cols: number, rows: number) {
      this.cols = cols;
      this.rows = rows;
      for (const listener of this.resizes) listener({ cols, rows });
    }
    write(bytes: Uint8Array, done?: () => void) {
      this.written.push(bytes);
      done?.();
    }
    onData(listener: Listener<string>) {
      this.data.push(listener);
      return { dispose: () => undefined };
    }
    onBinary() {
      return { dispose: () => undefined };
    }
    onResize(listener: Listener<{ cols: number; rows: number }>) {
      this.resizes.push(listener);
      return { dispose: () => undefined };
    }
    dispose() {
      this.disposed = true;
    }
    type(text: string) {
      for (const listener of this.data) listener(text);
    }
  }
  return { FakeTerminal };
});
vi.mock("@xterm/xterm", () => ({ Terminal: xterm.FakeTerminal }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    proposeDimensions() {
      return { cols: 100, rows: 30 };
    }
  },
}));
vi.mock("@xterm/addon-webgl", () => ({
  // jsdom has no WebGL2, so the addon refuses and the DOM renderer is used.
  WebglAddon: class {
    constructor() {
      throw new Error("WebGL2 not supported");
    }
  },
}));

const KEY = `ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI${"B".repeat(43)}`;
const PATH = "/owner/nodes/node-one/workspaces/test/shell";
type Body = Record<string, unknown>;

function mount(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  queryClient.setQueryData(["auth-status"], { owner: true, signed_in: true });
  const router = createRouter({
    ...routerSearch,
    routeTree,
    history: createMemoryHistory({ initialEntries: [path] }),
    context: { queryClient },
  });
  const view = render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return { router, queryClient, view };
}
function stub(options: { state?: string; shell?: (body: Body, index: number) => unknown } = {}) {
  const state = { current: options.state ?? "Running" };
  const shellCalls: { body: Body; init: RequestInit }[] = [];
  const fetch = vi.fn(async (url: string, init?: RequestInit) => {
    if (url === PATH) {
      const body = JSON.parse(String(init?.body)) as Body;
      shellCalls.push({ body, init: init as RequestInit });
      const reply = options.shell
        ? options.shell(body, shellCalls.length - 1)
        : body.action === "close"
          ? { state: "closed" }
          : { state: "open", session: "s1" };
      return { ok: true, status: 200, json: async () => reply };
    }
    if (url === "/owner/nodes")
      return { ok: true, json: async () => [{ node: "node-one", name: "Carrot", state: "Ready", role: "" }] };
    if (url.endsWith("/start-work"))
      return {
        ok: true,
        json: async () => ({
          workspaces: [{ name: "test", state: state.current, mcp_delivery: "ready" }],
          windows_pilots: [
            { name: "test", state: state.current, context_supported: true, delete_supported: true },
          ],
          templates: {},
        }),
      };
    return { ok: true, json: async () => ({}) };
  });
  vi.stubGlobal("fetch", fetch);
  return { fetch, state, shellCalls };
}
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  xterm.FakeTerminal.instances.length = 0;
});

it("adds a Terminal tab that keeps the workspace kind", async () => {
  stub();
  mount("/workspaces/node-one/test/setup?kind=windows");
  const tabs = within(await screen.findByRole("navigation", { name: "Workspace sections" }));
  expect(tabs.getByRole("link", { name: "Terminal" })).toHaveAttribute(
    "href",
    "/workspaces/node-one/test/terminal?kind=windows",
  );
  cleanup();
  stub();
  mount("/workspaces/node-one/test/setup");
  expect(
    within(await screen.findByRole("navigation", { name: "Workspace sections" })).getByRole("link", {
      name: "Terminal",
    }),
  ).toHaveAttribute("href", "/workspaces/node-one/test/terminal");
});

it("connects only on request, shows the stream as bytes and takes typed input", async () => {
  const bytes = [0xe2, 0x82, 0xac];
  const { fetch, shellCalls } = stub({
    shell: (body, index) => {
      if (body.action === "close") return { state: "closed" };
      return index === 1
        ? { state: "open", session: "s1", output: toHex(Uint8Array.of(...bytes.slice(0, 2))) }
        : index === 2
          ? { state: "open", output: toHex(Uint8Array.of(bytes[2] as number)) }
          : { state: "open", session: "s1" };
    },
  });
  mount("/workspaces/node-one/test/terminal");
  const connect = await screen.findByRole("button", { name: "Connect terminal" });
  expect(connect).toBeEnabled();
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(fetch.mock.calls.some(([url]) => url === PATH)).toBe(false);
  expect(xterm.FakeTerminal.instances).toHaveLength(0);

  fireEvent.click(connect);
  expect(await screen.findByRole("button", { name: "Disconnect" })).toBeVisible();
  await waitFor(() => expect(shellCalls.length).toBeGreaterThan(0));
  expect(shellCalls[0]?.body).toEqual({ action: "open", windows: false, cols: 100, rows: 30 });
  expect(shellCalls[0]?.init).toMatchObject({
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", "x-vegetableos-terminal": "1" },
  });
  expect(screen.getByRole("region", { name: "Workspace terminal" })).toBeInTheDocument();
  expect(await screen.findByText("Connected")).toBeVisible();

  const term = xterm.FakeTerminal.instances[0];
  await waitFor(() => expect(term?.written.length).toBe(2));
  expect(term?.written.every((chunk) => chunk instanceof Uint8Array)).toBe(true);
  expect(
    new TextDecoder().decode(Uint8Array.of(...(term?.written ?? []).flatMap((chunk) => [...chunk]))),
  ).toBe("€");

  act(() => term?.type("ls\r"));
  await waitFor(() =>
    expect(shellCalls.some((call) => call.body.input === toHex(Uint8Array.of(0x6c, 0x73, 0x0d)))).toBe(true),
  );
  const sentWithInput = shellCalls.filter((call) => call.body.input !== undefined);
  expect(sentWithInput).toHaveLength(1);
  expect(sentWithInput[0]?.body).toMatchObject({ action: "poll", windows: false, session: "s1" });

  act(() => term?.resize(120, 40));
  await waitFor(() =>
    expect(shellCalls.some((call) => call.body.cols === 120 && call.body.rows === 40)).toBe(true),
  );

  fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
  expect(await screen.findByRole("button", { name: "Connect terminal" })).toBeVisible();
  expect(screen.getByText("Disconnected.")).toBeVisible();
  await waitFor(() =>
    expect(shellCalls.at(-1)?.body).toEqual({ action: "close", windows: false, session: "s1" }),
  );
  expect(shellCalls.at(-1)?.init.keepalive).toBe(true);
  expect(term?.disposed).toBe(true);
  const count = shellCalls.length;
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(shellCalls).toHaveLength(count);
});

it("releases the session and disposes the terminal when the page unmounts", async () => {
  const { shellCalls } = stub();
  const { view } = mount("/workspaces/node-one/test/terminal");
  fireEvent.click(await screen.findByRole("button", { name: "Connect terminal" }));
  await waitFor(() => expect(shellCalls.length).toBeGreaterThan(1));
  const term = xterm.FakeTerminal.instances[0];
  view.unmount();
  expect(term?.disposed).toBe(true);
  await waitFor(() => expect(shellCalls.at(-1)?.body.action).toBe("close"));
});

it("disables Connect for a stopped workspace and sends nothing", async () => {
  const { fetch } = stub({ state: "Stopped" });
  mount("/workspaces/node-one/test/terminal");
  expect(await screen.findByText(/This workspace is stopped/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Connect terminal" })).toBeDisabled();
  expect(fetch.mock.calls.some(([url]) => url === PATH)).toBe(false);
});

it("disconnects when the workspace stops while connected", async () => {
  const { state, shellCalls } = stub();
  const { queryClient } = mount("/workspaces/node-one/test/terminal");
  fireEvent.click(await screen.findByRole("button", { name: "Connect terminal" }));
  expect(await screen.findByRole("button", { name: "Disconnect" })).toBeVisible();
  state.current = "Stopped";
  await act(() => queryClient.invalidateQueries({ queryKey: ["start-work", "node-one"] }));
  expect(await screen.findByText("The workspace stopped, so the terminal was disconnected.")).toBeVisible();
  expect(screen.getByRole("button", { name: "Connect terminal" })).toBeDisabled();
  await waitFor(() => expect(shellCalls.at(-1)?.body.action).toBe("close"));
});

it("reports a session the guest ended and lets the owner connect again", async () => {
  const { shellCalls } = stub({
    shell: (body) =>
      body.action === "open"
        ? { state: "open", session: "s1" }
        : { state: "closed", message: "Shell exited" },
  });
  mount("/workspaces/node-one/test/terminal");
  fireEvent.click(await screen.findByRole("button", { name: "Connect terminal" }));
  expect(await screen.findByText("Shell exited")).toBeVisible();
  const again = await screen.findByRole("button", { name: "Connect again" });
  fireEvent.click(again);
  await waitFor(() => expect(shellCalls.filter((call) => call.body.action === "open")).toHaveLength(2));
  expect(xterm.FakeTerminal.instances).toHaveLength(2);
  expect(xterm.FakeTerminal.instances[0]?.disposed).toBe(true);
});

it("shows a closed message when the connection fails", async () => {
  const fetch = vi.fn(async (url: string) => {
    if (url === PATH) return { ok: false, status: 403, json: async () => ({}) };
    if (url.endsWith("/start-work"))
      return {
        ok: true,
        json: async () => ({ workspaces: [{ name: "test", state: "Running" }], templates: {} }),
      };
    return { ok: true, json: async () => ({}) };
  });
  vi.stubGlobal("fetch", fetch);
  mount("/workspaces/node-one/test/terminal");
  fireEvent.click(await screen.findByRole("button", { name: "Connect terminal" }));
  expect(await screen.findByText("Your owner session ended. Sign in again.")).toBeVisible();
});

describe("Windows", () => {
  const url = "/workspaces/node-one/test/terminal?kind=windows";

  it("connects to Windows without a manually supplied host key", async () => {
    const { shellCalls } = stub();
    mount(url);
    fireEvent.click(await screen.findByRole("button", { name: "Connect terminal" }));
    await waitFor(() =>
      expect(shellCalls[0]?.body).toEqual({
        action: "open",
        windows: true,
        cols: 100,
        rows: 30,
      }),
    );
  });

  it("offers SSH recovery and rejects an invalid manual host key", async () => {
    const { shellCalls } = stub();
    mount(url);
    fireEvent.click(await screen.findByText("Windows SSH recovery"));
    expect(screen.getByText(/enable-ssh\.ps1/)).toBeVisible();
    expect(
      screen.getByText(String.raw`Get-Content C:\ProgramData\ssh\ssh_host_ed25519_key.pub`),
    ).toBeVisible();
    const setup = screen.getAllByRole("link", { name: "Set up" }).at(-1);
    expect(setup).toHaveAttribute("href", "/workspaces/node-one/test/setup?kind=windows#windows-desktop");
    const field = screen.getByLabelText("Windows host public key (Ed25519)");
    const terminal = within(screen.getByRole("region", { name: "Terminal" }));
    fireEvent.change(field, { target: { value: "ssh-rsa AAAAB3NzaC1yc2E" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect terminal" }));
    expect(await terminal.findByRole("alert")).toHaveTextContent(/Paste the Ed25519 host public key/);
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(shellCalls).toHaveLength(0);
    expect(xterm.FakeTerminal.instances).toHaveLength(0);
  });

  it("opens a Windows session with the pasted key, without its comment, as user veg", async () => {
    const { shellCalls } = stub();
    mount(url);
    fireEvent.click(await screen.findByText("Windows SSH recovery"));
    fireEvent.change(await screen.findByLabelText("Windows host public key (Ed25519)"), {
      target: { value: `${KEY} root@WIN\r\n` },
    });
    fireEvent.click(screen.getByRole("button", { name: "Connect terminal" }));
    await waitFor(() => expect(shellCalls.length).toBeGreaterThan(1));
    expect(shellCalls[0]?.body).toEqual({
      action: "open",
      windows: true,
      host_key: KEY,
      cols: 100,
      rows: 30,
    });
    expect(shellCalls[1]?.body).toEqual({ action: "poll", windows: true, session: "s1" });
    expect(screen.getByLabelText("Windows host public key (Ed25519)")).toHaveAttribute("readonly");
    expect(screen.getByText(/over SSH as veg/)).toBeVisible();
  });

  it("stays disabled for a stopped Windows workspace", async () => {
    stub({ state: "Stopped" });
    mount(url);
    expect(await screen.findByText(/This workspace is stopped/)).toBeVisible();
    expect(screen.getByRole("button", { name: "Connect terminal" })).toBeDisabled();
  });
});
