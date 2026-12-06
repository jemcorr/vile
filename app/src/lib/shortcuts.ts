import type { KeyLike } from "./keymap";

export function isMacPlatform(platform: string): boolean {
  return /Mac|iPhone|iPad|iPod/i.test(platform);
}

export type Platform = "mac" | "other";

export function platformOf(platform: string): Platform {
  return isMacPlatform(platform) ? "mac" : "other";
}

/**
 * One key chord. `primary` is Cmd on macOS and Ctrl elsewhere. `ctrl` is a literal Control key,
 * which is needed on macOS only, and it is never set for an ordinary shortcut.
 */
export interface Combo {
  key: string;
  primary?: boolean;
  shift?: boolean;
  alt?: boolean;
  ctrl?: boolean;
}

export type Scope = "global" | "board" | "slots" | "ribbon" | "picker" | "dialog";

export interface Shortcut {
  id: string;
  label: string;
  scope: Scope;
  /** True when the shortcut still works while a text field has focus. */
  inText: boolean;
  mac: Combo[];
  other: Combo[];
}

export const SHORTCUT_LIST: Shortcut[] = [
  {
    id: "open",
    label: "Open a layout",
    scope: "global",
    inText: true,
    mac: [{ key: "o", primary: true }],
    other: [{ key: "o", primary: true }],
  },
  {
    id: "openKeyboard",
    label: "Open from keyboard…",
    scope: "global",
    inText: true,
    mac: [{ key: "o", primary: true, shift: true }],
    other: [{ key: "o", primary: true, shift: true }],
  },
  {
    id: "save",
    label: "Save",
    scope: "global",
    inText: true,
    mac: [{ key: "s", primary: true }],
    other: [{ key: "s", primary: true }],
  },
  {
    id: "saveAs",
    label: "Save as…",
    scope: "global",
    inText: true,
    mac: [{ key: "s", primary: true, shift: true }],
    other: [{ key: "s", primary: true, shift: true }],
  },
  {
    id: "undo",
    label: "Undo",
    scope: "global",
    inText: false,
    mac: [{ key: "z", primary: true }],
    other: [{ key: "z", primary: true }],
  },
  {
    id: "redo",
    label: "Redo",
    scope: "global",
    inText: false,
    mac: [{ key: "z", primary: true, shift: true }],
    other: [
      { key: "z", primary: true, shift: true },
      { key: "y", primary: true },
    ],
  },
  {
    id: "palette",
    label: "Command palette",
    scope: "global",
    inText: true,
    mac: [{ key: "k", primary: true }],
    other: [{ key: "k", primary: true }],
  },
  {
    id: "zoomIn",
    label: "Zoom in",
    scope: "global",
    inText: true,
    mac: [
      { key: "=", primary: true },
      { key: "+", primary: true, shift: true },
      { key: "+", primary: true },
    ],
    other: [
      { key: "=", primary: true },
      { key: "+", primary: true, shift: true },
      { key: "+", primary: true },
    ],
  },
  {
    id: "zoomOut",
    label: "Zoom out",
    scope: "global",
    inText: true,
    mac: [
      { key: "-", primary: true },
      { key: "_", primary: true, shift: true },
    ],
    other: [
      { key: "-", primary: true },
      { key: "_", primary: true, shift: true },
    ],
  },
  {
    id: "zoomFit",
    label: "Fit keyboard",
    scope: "global",
    inText: true,
    mac: [{ key: "0", primary: true }],
    other: [{ key: "0", primary: true }],
  },
  {
    id: "copyKeys",
    label: "Copy",
    scope: "board",
    inText: false,
    mac: [{ key: "c", primary: true }],
    other: [{ key: "c", primary: true }],
  },
  {
    id: "cutKeys",
    label: "Cut",
    scope: "board",
    inText: false,
    mac: [{ key: "x", primary: true }],
    other: [{ key: "x", primary: true }],
  },
  {
    id: "pasteKeys",
    label: "Paste",
    scope: "board",
    inText: false,
    mac: [{ key: "v", primary: true }],
    other: [{ key: "v", primary: true }],
  },
  {
    id: "duplicateSlots",
    label: "Duplicate slot",
    scope: "slots",
    inText: false,
    mac: [{ key: "d", primary: true }],
    other: [{ key: "d", primary: true }],
  },
  {
    id: "clearKeys",
    label: "Clear",
    scope: "board",
    inText: false,
    mac: [{ key: "Delete" }, { key: "Backspace" }],
    other: [{ key: "Delete" }, { key: "Backspace" }],
  },
  {
    id: "editKey",
    label: "Type keycode",
    scope: "board",
    inText: false,
    mac: [{ key: "Enter" }],
    other: [{ key: "Enter" }],
  },
  {
    id: "nextRegion",
    label: "Next area",
    scope: "global",
    inText: true,
    mac: [{ key: "Tab", ctrl: true }],
    other: [{ key: "Tab", primary: true }],
  },
  {
    id: "previousRegion",
    label: "Previous area",
    scope: "global",
    inText: true,
    mac: [{ key: "Tab", ctrl: true, shift: true }],
    other: [{ key: "Tab", primary: true, shift: true }],
  },
  {
    id: "workspace1",
    label: "Keymap",
    scope: "global",
    inText: true,
    mac: [{ key: "1", primary: true }],
    other: [{ key: "1", primary: true }],
  },
  {
    id: "workspace2",
    label: "Combos",
    scope: "global",
    inText: true,
    mac: [{ key: "2", primary: true }],
    other: [{ key: "2", primary: true }],
  },
  {
    id: "workspace3",
    label: "Macros",
    scope: "global",
    inText: true,
    mac: [{ key: "3", primary: true }],
    other: [{ key: "3", primary: true }],
  },
  {
    id: "workspace4",
    label: "Tap dances",
    scope: "global",
    inText: true,
    mac: [{ key: "4", primary: true }],
    other: [{ key: "4", primary: true }],
  },
  {
    id: "workspace5",
    label: "Key overrides",
    scope: "global",
    inText: true,
    mac: [{ key: "5", primary: true }],
    other: [{ key: "5", primary: true }],
  },
  {
    id: "workspace6",
    label: "Alt repeat",
    scope: "global",
    inText: true,
    mac: [{ key: "6", primary: true }],
    other: [{ key: "6", primary: true }],
  },
  {
    id: "renameLayer",
    label: "Rename layer",
    scope: "ribbon",
    inText: false,
    mac: [{ key: "r", primary: true }],
    other: [{ key: "r", primary: true }],
  },
  {
    id: "contextMenu",
    label: "Open the context menu",
    scope: "board",
    inText: false,
    mac: [{ key: "Enter", alt: true }],
    other: [{ key: "Enter", alt: true }],
  },
  {
    id: "selectAll",
    label: "Select all",
    scope: "board",
    inText: false,
    mac: [{ key: "a", primary: true }],
    other: [{ key: "a", primary: true }],
  },
  {
    id: "findKeycode",
    label: "Find a keycode",
    scope: "global",
    inText: true,
    mac: [{ key: "f", primary: true }],
    other: [{ key: "f", primary: true }],
  },
  {
    id: "shortcuts",
    label: "Keyboard shortcuts",
    scope: "global",
    inText: true,
    mac: [{ key: "/", primary: true }],
    other: [{ key: "/", primary: true }],
  },
];

export function shortcut(id: string): Shortcut {
  const found = SHORTCUT_LIST.find((entry) => entry.id === id);
  if (!found) throw new Error(`Unknown shortcut: ${id}`);
  return found;
}

/** Whether the key event is exactly this combo on this platform. Unrequested modifiers must be up. */
export function matches(e: KeyLike, combo: Combo, platform: Platform): boolean {
  const mac = platform === "mac";
  const wantMeta = !!combo.primary && mac;
  const wantCtrl = (!!combo.primary && !mac) || !!combo.ctrl;
  if (e.metaKey !== wantMeta || e.ctrlKey !== wantCtrl) return false;
  if (e.shiftKey !== !!combo.shift || e.altKey !== !!combo.alt) return false;
  if (combo.key.length === 1) return e.key.toLowerCase() === combo.key.toLowerCase();
  return e.key === combo.key;
}

/** The first id, in the order given, that has a combo matching the event on this platform. */
export function matchShortcut(e: KeyLike, ids: string[], platform: Platform): string | null {
  for (const id of ids) {
    const entry = shortcut(id);
    const combos = platform === "mac" ? entry.mac : entry.other;
    if (combos.some((combo) => matches(e, combo, platform))) return id;
  }
  return null;
}

const KEY_GLYPHS: Record<string, string> = {
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
};

function keyLabel(key: string): string {
  if (key in KEY_GLYPHS) return KEY_GLYPHS[key]!;
  if (key === "-") return "−";
  return key.length === 1 ? key.toUpperCase() : key;
}

export function formatCombo(combo: Combo, platform: Platform): string {
  const key = keyLabel(combo.key);
  if (platform === "mac") {
    return `${combo.ctrl ? "⌃" : ""}${combo.alt ? "⌥" : ""}${combo.shift ? "⇧" : ""}${combo.primary ? "⌘" : ""}${key}`;
  }
  return `${combo.primary || combo.ctrl ? "Ctrl+" : ""}${combo.alt ? "Alt+" : ""}${combo.shift ? "Shift+" : ""}${key}`;
}

/** The label of a shortcut's first combo on the platform, or "" when it has none. */
export function formatShortcut(id: string, platform: string): string {
  const p = platformOf(platform);
  const entry = shortcut(id);
  const first = (p === "mac" ? entry.mac : entry.other)[0];
  return first ? formatCombo(first, p) : "";
}

/** A key handled outside the registry, listed in the shortcuts sheet for documentation only. */
export interface KeyHint {
  label: string;
  scope: Scope;
  keys: { mac: string; other: string };
}

export const KEY_HINTS: KeyHint[] = [
  { scope: "board", label: "Move the cursor", keys: { mac: "← → ↑ ↓", other: "← → ↑ ↓" } },
  { scope: "board", label: "Grow the selection", keys: { mac: "⇧ arrows", other: "Shift+arrows" } },
  { scope: "board", label: "Select or deselect a key", keys: { mac: "Space", other: "Space" } },
  { scope: "board", label: "Choose layer 0–9 (Keymap)", keys: { mac: "0–9", other: "0–9" } },
  { scope: "board", label: "Clear selection or close", keys: { mac: "Escape", other: "Escape" } },
  { scope: "ribbon", label: "Next or previous layer", keys: { mac: "← →", other: "← →" } },
  { scope: "slots", label: "Move between slots", keys: { mac: "← → ↑ ↓", other: "← → ↑ ↓" } },
  { scope: "slots", label: "Edit the active slot", keys: { mac: "Enter", other: "Enter" } },
  { scope: "picker", label: "Move the highlight", keys: { mac: "↑ ↓", other: "↑ ↓" } },
  { scope: "picker", label: "Pick the highlighted keycode", keys: { mac: "Enter", other: "Enter" } },
  { scope: "picker", label: "Back to the search field", keys: { mac: "Escape", other: "Escape" } },
  {
    scope: "dialog",
    label: "Next or previous control",
    keys: { mac: "Tab / ⇧Tab", other: "Tab / Shift+Tab" },
  },
  { scope: "dialog", label: "Close", keys: { mac: "Escape", other: "Escape" } },
  { scope: "global", label: "Move inside a group", keys: { mac: "Arrows, Home, End", other: "Arrows, Home, End" } },
];

/**
 * The Tauri accelerator for a shortcut's first mac combo, or null when it has none.
 * Single letters are uppercased. Other keys (digits, `=`, `-`, `/`, `Tab`, `Enter`) pass through.
 */
export function acceleratorFor(id: string): string | null {
  const combo = SHORTCUT_LIST.find((entry) => entry.id === id)?.mac[0];
  if (!combo) return null;
  const parts: string[] = [];
  if (combo.primary) parts.push("CmdOrCtrl");
  if (combo.ctrl) parts.push("Ctrl");
  if (combo.alt) parts.push("Alt");
  if (combo.shift) parts.push("Shift");
  parts.push(/^[a-z]$/i.test(combo.key) ? combo.key.toUpperCase() : combo.key);
  return parts.join("+");
}
