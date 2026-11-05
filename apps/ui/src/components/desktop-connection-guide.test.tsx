import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DesktopConnectionGuide, SshConnectionGuide } from "./desktop-connection-guide";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("DesktopConnectionGuide", () => {
  it("renders workspace connection guidance with exact workspace name and host alias", () => {
    render(<SshConnectionGuide workspaceName="alpha-project" />);

    expect(screen.getByText("veg workspace ssh-config alpha-project --write")).toBeInTheDocument();
    expect(screen.getByText("veg-workspace-alpha-project")).toBeInTheDocument();
    expect(screen.getByText(/The command checks and tells you what is missing/)).toBeInTheDocument();
    expect(screen.getByText("Run one command on your computer")).toBeInTheDocument();
    expect(screen.getByText("Open T3 Code")).toBeInTheDocument();
    expect(screen.getByText("Try a first prompt")).toBeInTheDocument();
    expect(
      screen.getByText(/list files and summarize this workspace without changing files/i),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "T3 Code Install Guide" })).toHaveAttribute(
      "href",
      "https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md",
    );
    expect(screen.getByRole("link", { name: "T3 Code Remote Access Guide" })).toHaveAttribute(
      "href",
      "https://github.com/pingdotgg/t3code/blob/main/docs/user/remote-access.md",
    );
    expect(screen.getByRole("link", { name: "T3 Code Release v0.1.6" })).toHaveAttribute(
      "href",
      "https://github.com/pingdotgg/t3code/releases/tag/v0.1.6",
    );
  });

  it("does not confuse hub and guest identity or copy malformed names into a shell command", () => {
    const { unmount } = render(<SshConnectionGuide workspaceName="website" />);
    expect(screen.getByText(/The command pins the workspace/)).not.toBeVisible();
    fireEvent.click(screen.getByText("Security and troubleshooting"));
    expect(screen.getByText(/The command pins the workspace/)).toBeVisible();
    expect(screen.getByText(/never forward SSH agents/)).toBeVisible();
    expect(screen.getByText("veg workspace ssh-config website --uninstall")).toBeVisible();
    unmount();
    render(<SshConnectionGuide workspaceName="website; touch unsafe" />);
    expect(screen.getByRole("alert")).toHaveTextContent("cannot be used in a setup command");
    expect(screen.queryByRole("button", { name: "Copy command" })).toBeNull();
  });

  it("handles clipboard copying with truthful status feedback", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", { clipboard: { writeText } });

    render(<SshConnectionGuide workspaceName="my-box" />);

    const copyBtn = screen.getByRole("button", { name: "Copy command" });
    fireEvent.click(copyBtn);

    expect(writeText).toHaveBeenCalledWith("veg workspace ssh-config my-box --write");
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Copied" })).toBeInTheDocument();
    });
  });

  it("copies the exact SSH host", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    render(<SshConnectionGuide workspaceName="my-box" />);
    fireEvent.click(screen.getByRole("button", { name: "Copy host" }));
    expect(writeText).toHaveBeenCalledWith("veg-workspace-my-box");
    expect(await screen.findByRole("button", { name: "Host copied" })).toBeVisible();
  });

  it("handles clipboard copy failure truthfully without false success", async () => {
    const writeText = vi.fn().mockRejectedValue(new Error("Clipboard denied"));
    vi.stubGlobal("navigator", { clipboard: { writeText } });

    render(<SshConnectionGuide workspaceName="my-box" />);

    const copyBtn = screen.getByRole("button", { name: "Copy command" });
    fireEvent.click(copyBtn);

    expect(
      await screen.findByText("Could not copy automatically. Select the text to copy manually."),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copy command" })).toBeInTheDocument();
  });
});

it("leads with T3 Connect and keeps SSH secondary", () => {
  render(<DesktopConnectionGuide workspaceName="demo" enabled />);
  const headings = screen.getAllByRole("heading").map((h) => h.textContent);
  expect(headings.slice(0, 3)).toEqual([
    "T3 Connect is on",
    "Set up T3 Connect",
    "Open from T3 Code or mobile",
  ]);
  fireEvent.click(screen.getByText("Do it yourself instead"));
  expect(screen.getByText("t3 connect login --headless")).toBeVisible();
  expect(screen.getByText("t3 up --connect")).toBeVisible();
  expect(screen.getByText("veg workspace ssh-config demo --write")).not.toBeVisible();
  fireEvent.click(screen.getByText("Connect over SSH instead"));
  expect(screen.getByText("veg workspace ssh-config demo --write")).toBeVisible();
});
