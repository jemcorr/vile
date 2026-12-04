import { formatShortcut, SHORTCUT_LIST } from "./shortcuts";

export interface PaletteCommand {
  id: string;
  title: string;
  arg: "none" | "layer";
  shortcut?: string;
}

export const COMMANDS: PaletteCommand[] = [
  { id: "open", title: "Open file…", arg: "none" },
  { id: "openKeyboard", title: "Open from keyboard…", arg: "none" },
  { id: "compareKeyboard", title: "Compare with keyboard…", arg: "none" },
  { id: "writeKeyboard", title: "Write to keyboard…", arg: "none" },
  { id: "cleanJournals", title: "Clean up journals…", arg: "none" },
  { id: "save", title: "Save", arg: "none" },
  { id: "saveAs", title: "Save as…", arg: "none" },
  { id: "exportPng", title: "Export PNG…", arg: "none" },
  { id: "undo", title: "Undo", arg: "none" },
  { id: "redo", title: "Redo", arg: "none" },
  { id: "renameLayer", title: "Layer: rename…", arg: "none" },
  { id: "clearLayer", title: "Layer: clear to KC_NO", arg: "none" },
  { id: "transparentLayer", title: "Layer: make transparent", arg: "none" },
  { id: "copyLayer", title: "Layer: copy", arg: "none" },
  { id: "pasteLayer", title: "Layer: paste", arg: "none" },
  { id: "swapLayer", title: "Layer: swap with…", arg: "layer" },
  { id: "moveLayer", title: "Layer: move to…", arg: "layer" },
  { id: "mirrorLeftToRight", title: "Layer: mirror left to right", arg: "none" },
  { id: "mirrorRightToLeft", title: "Layer: mirror right to left", arg: "none" },
  { id: "mirrorSwap", title: "Layer: swap halves", arg: "none" },
  { id: "diffDisk", title: "Compare with the last save", arg: "none" },
  { id: "diffGit", title: "Compare with the last Git commit", arg: "none" },
  { id: "diffDevice", title: "Compare with the last keyboard read", arg: "none" },
  { id: "panelDiff", title: "Review changes", arg: "none" },
  { id: "panelCombos", title: "Panel: combos", arg: "none" },
  { id: "panelMacros", title: "Panel: macros", arg: "none" },
  { id: "panelTapDances", title: "Panel: tap dances", arg: "none" },
  { id: "panelKeyOverrides", title: "Panel: key overrides", arg: "none" },
  { id: "panelAltRepeat", title: "Panel: alt repeat keys", arg: "none" },
  { id: "toggleComboOverlay", title: "View: toggle combo overlay", arg: "none" },
  { id: "zoomIn", title: "View: zoom in", arg: "none" },
  { id: "zoomOut", title: "View: zoom out", arg: "none" },
  { id: "zoomFit", title: "View: fit keyboard", arg: "none" },
  { id: "checkUpdates", title: "Check for updates", arg: "none" },
  { id: "restartToUpdate", title: "Restart to update", arg: "none" },
  { id: "autoUpdatesOff", title: "Updates: turn off automatic checks", arg: "none" },
  { id: "autoUpdatesOn", title: "Updates: turn on automatic checks", arg: "none" },
  { id: "panelKeymap", title: "Panel: keymap", arg: "none" },
  { id: "themeSystem", title: "Theme: follow system", arg: "none" },
  { id: "themeLight", title: "Theme: light", arg: "none" },
  { id: "themeDark", title: "Theme: dark", arg: "none" },
  { id: "viewKeyboard", title: "View: keyboard layout", arg: "none" },
  { id: "viewMatrix", title: "View: matrix", arg: "none" },
  { id: "toggleInspector", title: "View: show or hide the inspector", arg: "none" },
  { id: "goToLayer", title: "Layer: go to…", arg: "layer" },
  { id: "findKeycode", title: "Find a keycode", arg: "none" },
  { id: "shortcuts", title: "Help: keyboard shortcuts", arg: "none" },
];

/**
 * Commands that work without a layout, so they never get the "Open a layout first" reason:
 * update and journal commands, theme commands, and the keyboard shortcut help.
 */
const NO_LAYOUT_COMMANDS = new Set([
  "checkUpdates",
  "restartToUpdate",
  "autoUpdatesOff",
  "autoUpdatesOn",
  "themeSystem",
  "themeLight",
  "themeDark",
  "shortcuts",
]);

COMMANDS.push(
  { id: "clearKeys", title: "Clear selected keys", arg: "none" },
  { id: "transparentKeys", title: "Make selected keys transparent", arg: "none" },
  { id: "copyKeys", title: "Copy selected keys", arg: "none" },
  { id: "cutKeys", title: "Cut selected keys", arg: "none" },
  { id: "pasteKeys", title: "Paste keys", arg: "none" },
  { id: "swapKeys", title: "Swap selected keys with…", arg: "none" },
  { id: "editKey", title: "Type keycode", arg: "none" },
);
const SHORTCUT_IDS = new Set(SHORTCUT_LIST.map((entry) => entry.id));

export function updateShortcutLabels(platform: string): void {
  for (const command of COMMANDS) {
    command.shortcut = SHORTCUT_IDS.has(command.id) ? formatShortcut(command.id, platform) : "";
  }
}

updateShortcutLabels(typeof navigator === "undefined" ? "" : navigator.platform);
export function commandReason(
  id: string,
  view: {
    canUndo: boolean;
    canRedo: boolean;
    board: { canMirror?: boolean } | null;
    keyboard?: unknown;
  } | null,
  hasSelection: boolean,
): string {
  if (id === "open" || id === "openKeyboard" || id === "cleanJournals" || NO_LAYOUT_COMMANDS.has(id)) return "";
  if (!view) return "Open a layout first";
  if (id === "diffDevice" && !view.keyboard) return "Read the keyboard first";
  if (id === "undo" && !view.canUndo) return "Nothing to undo";
  if (id === "redo" && !view.canRedo) return "Nothing to redo";
  if (id.startsWith("mirror") && !view.board?.canMirror)
    return "The definition does not supply validated left/right pairs";
  if (
    [
      "clearKeys",
      "transparentKeys",
      "copyKeys",
      "cutKeys",
      "pasteKeys",
      "swapKeys",
      "editKey",
    ].includes(id) &&
    !hasSelection
  )
    return "Select a key first";
  return "";
}

/** How well a title matches a query: 3 prefix, 2 word prefix, 1 substring, 0.5 subsequence, else null. */
function score(title: string, q: string): number | null {
  const t = title.toLowerCase();
  if (t.startsWith(q)) return 3;
  if (t.split(/[\s:]+/).some((word) => word.startsWith(q))) return 2;
  if (t.includes(q)) return 1;
  let i = 0;
  for (const ch of t) {
    if (i < q.length && ch === q[i]) i++;
  }
  return i === q.length ? 0.5 : null;
}

export function filterCommands(
  query: string,
  commands: PaletteCommand[] = COMMANDS,
): PaletteCommand[] {
  const q = query.trim().toLowerCase();
  if (q === "") return [...commands];
  const scored: { command: PaletteCommand; score: number }[] = [];
  for (const command of commands) {
    const s = score(command.title, q);
    if (s !== null) scored.push({ command, score: s });
  }
  return scored.sort((a, b) => b.score - a.score).map((entry) => entry.command);
}

/** A layer number typed by the user, or null when it is not a number below layerCount. */
export function parseLayerArg(text: string, layerCount: number): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const n = Number(trimmed);
  return n < layerCount ? n : null;
}
