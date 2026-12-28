import { expect, it } from "vitest";
import {
  buttonMask,
  type DesktopInput,
  edited,
  isPaste,
  macShortcut,
  paste,
  scancode,
  typed,
} from "./desktop-input";

const key = (
  code: string,
  held: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>>,
) => ({
  code,
  key: "",
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...held,
});
const presses = (input: DesktopInput[] | undefined) =>
  input?.flatMap((one) => (one.t === "key" ? [`${one.down ? "+" : "-"}${one.code.toString(16)}`] : [one.t]));

it("names keys by where they are", () => {
  expect(["KeyA", "Digit1", "F12", "ArrowLeft", "AltRight", "MetaLeft"].map(scancode)).toEqual([
    0x1e, 0x02, 0x58, 0x14b, 0x138, 0x15b,
  ]);
  expect(scancode("Unidentified")).toBeUndefined();
});

it("gives the guest the text before it presses paste", () => {
  expect(paste("hé\n")[0]).toEqual({ t: "clip", text: "hé\n" });
  expect(presses(paste("x"))).toEqual(["clip", "release", "+1d", "+2f", "-2f", "-1d"]);
});

it("keeps holding what the owner holds after a paste", () => {
  expect(presses(paste(undefined, [0x1d]))).toEqual(["release", "+1d", "+2f", "-2f", "-1d", "+1d"]);
  // Ctrl+Shift+V is another shortcut than Ctrl+V.
  expect(presses(paste(undefined, [0x1d, 0x2a]))?.slice(0, 4)).toEqual(["release", "+1d", "+2a", "+2f"]);
});

it("follows a phone that rewrites the word it is guessing", () => {
  expect(presses(edited("  h", "  he"))).toEqual(["+12", "-12"]);
  expect(presses(edited("  hel", "  hel"))).toEqual([]);
  expect(presses(edited("  te", "  ab"))).toEqual(["+e", "-e", "+e", "-e", "+1e", "-1e", "+30", "-30"]);
  expect(presses(edited("  ", " "))).toEqual(["+e", "-e"]);
});

it("knows each system's paste shortcut", () => {
  expect(isPaste(key("KeyV", { ctrlKey: true }), false)).toBe(true);
  expect(isPaste(key("KeyV", { metaKey: true }), true)).toBe(true);
  expect(isPaste(key("KeyV", { ctrlKey: true }), true)).toBe(false);
  // AltGr reports Ctrl and Alt.
  expect(isPaste(key("KeyV", { ctrlKey: true, altKey: true }), false)).toBe(false);
});

it("turns a Mac's ⌘ into Ctrl", () => {
  expect(presses(macShortcut(key("KeyC", { metaKey: true })))).toEqual([
    "release",
    "+1d",
    "+2e",
    "-2e",
    "-1d",
  ]);
  expect(presses(macShortcut(key("KeyZ", { metaKey: true, shiftKey: true })))).toEqual([
    "release",
    "+1d",
    "+2a",
    "+2c",
    "-2c",
    "-2a",
    "-1d",
  ]);
  // Its release would never come.
  expect(presses(macShortcut(key("Backspace", { metaKey: true })))).toEqual(["release", "+e", "-e"]);
  expect(macShortcut(key("ShiftLeft", { metaKey: true }))).toBeUndefined();
});

it("types a phone's text", () => {
  expect(presses(typed("a B\n"))).toEqual([
    "+1e",
    "-1e",
    "+39",
    "-39",
    "+2a",
    "+30",
    "-30",
    "-2a",
    "+1c",
    "-1c",
  ]);
  expect(typed("é")).toEqual([]);
});

it("orders buttons as the guest does", () => {
  expect([1, 2, 4, 7].map(buttonMask)).toEqual([1, 4, 2, 7]);
});
