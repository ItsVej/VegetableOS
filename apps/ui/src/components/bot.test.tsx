import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { Bot, PhoneQr, phoneUrl } from "./bot";

afterEach(() => vi.unstubAllGlobals());
it("renders a local QR containing only a public URL", () => {
  expect(phoneUrl("bot.example.net")).toBe("https://bot.example.net/connect-phone");
  expect(() => phoneUrl("bot.example.net/?token=x")).toThrow();
  for (const host of ["a..b", "-a.example.net", "a-.example.net", "127.0.0.1", `${"a".repeat(64)}.net`])
    expect(() => phoneUrl(host)).toThrow();
  render(<PhoneQr url={phoneUrl("bot.example.net")} />);
  expect(screen.getByRole("img")).toHaveAttribute("viewBox");
  expect(screen.getByRole("img").querySelector("path")?.getAttribute("d")).toContain("M");
});
it("requests a persistent two-agent team without approval fields", async () => {
  const fetch = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ status: "pending_change_set" }) });
  vi.stubGlobal("fetch", fetch);
  render(<Bot />);
  fireEvent.change(screen.getByLabelText("Bot node"), { target: { value: "node-1" } });
  fireEvent.change(screen.getByLabelText("Guest hostname"), { target: { value: "bot.example.net" } });
  fireEvent.click(screen.getByText("Add agent"));
  expect(screen.getByText("Agent 3")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Remove agent 3"));
  fireEvent.click(screen.getByText("Request install or team change"));
  await waitFor(() => expect(fetch).toHaveBeenCalledOnce());
  const call = fetch.mock.calls.at(0);
  if (!call) throw new Error("Missing request");
  const [url, options] = call;
  expect(url).toBe("/owner/nodes/node-1/bot");
  const config = JSON.parse(options.body);
  expect(config.agents).toHaveLength(2);
  expect(config.agents[0].delegates).toEqual(["reviewer"]);
  expect(config.approved).toBeUndefined();
  await waitFor(() => expect(screen.getByText(/pending_change_set/)).toBeInTheDocument());
});
