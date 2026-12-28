type KeyEvent = Pick<KeyboardEvent, "code" | "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

/** What the owner does, as the hub accepts it. Buttons are a mask: 1 left, 2 middle, 4 right. */
export type DesktopInput =
  | { t: "key"; code: number; down: boolean }
  | { t: "point"; x: number; y: number; buttons: number }
  | { t: "move"; dx: number; dy: number; buttons: number }
  | { t: "wheel"; up: boolean }
  | { t: "clip"; text: string }
  | { t: "ack"; frame: number }
  | { t: "release" };

const rows = [
  [0x02, "Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Tab"],
  [0x10, "KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight Enter ControlLeft"],
  [0x1e, "KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote Backquote ShiftLeft Backslash"],
  [
    0x2c,
    "KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash ShiftRight NumpadMultiply AltLeft Space CapsLock",
  ],
  [
    0x3b,
    "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 NumLock ScrollLock Numpad7 Numpad8 Numpad9 NumpadSubtract Numpad4 Numpad5 Numpad6 NumpadAdd Numpad1 Numpad2 Numpad3 Numpad0 NumpadDecimal",
  ],
] as const;
const codes = new Map<string, number>([
  ["Escape", 0x01],
  ["F11", 0x57],
  ["F12", 0x58],
  ["IntlBackslash", 0x56],
  ["NumpadEnter", 0x11c],
  ["ControlRight", 0x11d],
  ["NumpadDivide", 0x135],
  ["AltRight", 0x138],
  ["Home", 0x147],
  ["ArrowUp", 0x148],
  ["PageUp", 0x149],
  ["ArrowLeft", 0x14b],
  ["ArrowRight", 0x14d],
  ["End", 0x14f],
  ["ArrowDown", 0x150],
  ["PageDown", 0x151],
  ["Insert", 0x152],
  ["Delete", 0x153],
  ["MetaLeft", 0x15b],
  ["MetaRight", 0x15c],
]);
for (const [start, row] of rows) {
  for (const [offset, code] of row.split(" ").entries()) codes.set(code, start + offset);
}

const CTRL = 0x1d;
const SHIFT = 0x2a;
const V = 0x2f;
const BACKSPACE = 0x0e;

export const scancode = (code: string) => codes.get(code);

/** Ctrl+V, or ⌘V on a Mac: the browser hands over the clipboard only with its own paste event. */
export const isPaste = (event: KeyEvent, mac: boolean) =>
  event.code === "KeyV" && !event.altKey && (mac ? event.metaKey : event.ctrlKey && !event.metaKey);

const tap = (...keys: number[]): DesktopInput[] => [
  ...keys.map((code) => ({ t: "key" as const, code, down: true })),
  ...keys.reverse().map((code) => ({ t: "key" as const, code, down: false })),
];

const modifiers = new Set([CTRL, 0x11d, SHIFT, 0x36, 0x38, 0x138, 0x15b, 0x15c]);
export const isModifier = (code: number) => modifiers.has(code);

/** Presses exactly these keys, whatever is held, and then holds that again. */
const chord = (keys: number[], held: Iterable<number>): DesktopInput[] => [
  { t: "release" },
  ...tap(...keys),
  ...[...held].map((code) => ({ t: "key" as const, code, down: true })),
];
const shift = (held: Iterable<number>) =>
  [...held].some((code) => code === SHIFT || code === 0x36) ? [SHIFT] : [];

/** Presses the guest's paste shortcut, after giving it the owner's text if that is newer. */
export const paste = (text: string | undefined, held: Iterable<number> = []): DesktopInput[] => [
  ...(text === undefined ? [] : [{ t: "clip" as const, text }]),
  ...chord([CTRL, ...shift(held), V], held),
];

/**
 * On a Mac, ⌘ with a letter is what Ctrl with that letter is in the guest. No key's release
 * arrives while ⌘ is held, so the whole press goes at once.
 */
export function macShortcut(event: KeyEvent, held: Iterable<number> = []): DesktopInput[] | undefined {
  const code = codes.get(event.code);
  if (!event.metaKey || code === undefined || isModifier(code)) return;
  const control = /^(Key[A-Z]|Digit\d)$/.test(event.code) ? [CTRL] : [];
  return chord([...control, ...(event.shiftKey ? [SHIFT] : []), code], held);
}

const unshifted = "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./";
const shifted = '~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:"ZXCVBNM<>?';
const places =
  "Backquote Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight Backslash KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash".split(
    " ",
  );

/** Text from a phone's keyboard, which names no keys. Typed as on a US keyboard. */
export function typed(text: string): DesktopInput[] {
  return [...text].flatMap((character) => {
    if (character === " ") return tap(0x39);
    if (character === "\n") return tap(0x1c);
    const plain = unshifted.indexOf(character);
    const place = codes.get(places[plain >= 0 ? plain : shifted.indexOf(character)] ?? "");
    if (place === undefined) return [];
    return plain >= 0 ? tap(place) : tap(SHIFT, place);
  });
}

/** What a phone's keyboard did to its text field: it rewrites the word it is still guessing. */
export function edited(before: string, after: string): DesktopInput[] {
  const [old, now] = [[...before], [...after]];
  let same = 0;
  while (same < old.length && old[same] === now[same]) same++;
  return [...old.slice(same).flatMap(() => tap(BACKSPACE)), ...typed(now.slice(same).join(""))];
}

/** The browser counts right before middle; the guest counts middle before right. */
export const buttonMask = (buttons: number) => (buttons & 1) | ((buttons & 4) >> 1) | ((buttons & 2) << 1);
