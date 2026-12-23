import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { RecoveryCopy } from "./recovery-copy";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
const now = () => Math.floor(Date.now() / 1000);
it.each([
  [{ saved_at: null, held_by: [], problem: null }, "veg recover code", false],
  [
    { saved_at: null, held_by: [], problem: "disk full" },
    /can’t make a recovery copy of itself: disk full/,
    false,
  ],
  [{ saved_at: now(), held_by: [], problem: null }, /No other machine keeps/, true],
  [{ saved_at: now() - 600, held_by: ["a"], problem: null }, /One other machine keeps .* 10 min ago/, true],
  [{ saved_at: now() - 9000, held_by: ["a", "b"], problem: "disk full" }, /couldn’t save a newer copy/, true],
])("says plainly whether the hub can come back: %j", async (answer, text, download) => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => answer }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecoveryCopy />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(text)).toBeVisible();
  expect(!!screen.queryByRole("link", { name: "Download the encrypted copy" })).toBe(download);
});
