import type { Dir } from "./grid";
import type { Mode } from "./modes";
import type { Names } from "./types";
import { isMacPlatform, matchShortcut, platformOf } from "./shortcuts";

/** The short label of a layer tab: its name, or `L<n>`. */
export function layerTabName(names: Names | undefined, layer: number): string {
  return names?.layers[layer] || `L${layer}`;
}

export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

export { isMacPlatform };

export function primaryModifierDown(e: KeyLike, platform: string): boolean {
  return isMacPlatform(platform)
    ? e.metaKey && !e.ctrlKey && !e.altKey
    : e.ctrlKey && !e.metaKey && !e.altKey;
}

export function primaryModifierLabel(platform: string): string {
  return isMacPlatform(platform) ? "⌘" : "Ctrl+";
}

export type Action =
  | { kind: "move"; dir: Dir; extend?: boolean }
  | { kind: "layer"; layer: number }
  | { kind: "escape" }
  | { kind: "insert" }
  | { kind: "clear" }
  | { kind: "copy" }
  | { kind: "cut" }
  | { kind: "paste" }
  | { kind: "undo" }
  | { kind: "redo" }
  | { kind: "palette" }
  | { kind: "save" }
  | { kind: "saveAs" }
  | { kind: "open" }
  | { kind: "openKeyboard" }
  | { kind: "zoomIn" }
  | { kind: "zoomOut" }
  | { kind: "zoomFit" };

/** Shortcut id (from lib/shortcuts.ts) to the action it runs. */
const PRIMARY_ACTIONS: Record<string, Action> = {
  open: { kind: "open" },
  openKeyboard: { kind: "openKeyboard" },
  save: { kind: "save" },
  saveAs: { kind: "saveAs" },
  undo: { kind: "undo" },
  redo: { kind: "redo" },
  palette: { kind: "palette" },
  zoomIn: { kind: "zoomIn" },
  zoomOut: { kind: "zoomOut" },
  zoomFit: { kind: "zoomFit" },
  copyKeys: { kind: "copy" },
  cutKeys: { kind: "cut" },
  pasteKeys: { kind: "paste" },
};

/**
 * The action for a key press in the given mode, or null when the key does nothing.
 * Letter keys without the primary modifier never act: the keyboard firmware types them.
 */
export function actionFor(
  mode: Mode,
  e: KeyLike,
  platform = typeof navigator === "undefined" ? "" : navigator.platform,
): Action | null {
  if (mode !== "normal") return null;
  const id = matchShortcut(e, Object.keys(PRIMARY_ACTIONS), platformOf(platform));
  if (id !== null) return { ...PRIMARY_ACTIONS[id]! };
  if (e.ctrlKey || e.metaKey || e.altKey) return null;
  if (/^[0-9]$/.test(e.key)) return { kind: "layer", layer: Number(e.key) };
  const directions: Record<string, Dir> = {
    ArrowLeft: "left",
    ArrowRight: "right",
    ArrowUp: "up",
    ArrowDown: "down",
  };
  if (directions[e.key])
    return e.shiftKey
      ? { kind: "move", dir: directions[e.key]!, extend: true }
      : { kind: "move", dir: directions[e.key]! };
  if (e.key === "Delete" || e.key === "Backspace") return { kind: "clear" };
  if (e.key === "Enter") return { kind: "insert" };
  if (e.key === "Escape") return { kind: "escape" };
  return null;
}
