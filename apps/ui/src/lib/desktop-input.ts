type KeyEvent = {
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
};

const rows = [
  [0x02, "Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Tab"],
  [0x10, "KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight Enter"],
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
  ["NumpadDivide", 0x135],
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
]);
for (const [start, row] of rows) {
  for (const [offset, code] of row.split(" ").entries()) codes.set(code, start + offset);
}

export function desktopChord(event: KeyEvent): number[] | undefined {
  if (/^(Shift|Control|Alt|Meta)(Left|Right)$/.test(event.code)) return;
  const code = codes.get(event.code);
  if (code === undefined) return;
  const modifiers: number[] = [];
  if (event.ctrlKey) modifiers.push(0x1d);
  if (event.altKey) modifiers.push(0x38);
  if (event.shiftKey) modifiers.push(0x2a);
  if (event.metaKey) modifiers.push(0x15b);
  return [...modifiers.slice(0, 3), code];
}
