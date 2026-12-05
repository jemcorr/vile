import { CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu } from "@tauri-apps/api/menu";
import type { PredefinedMenuItemOptions } from "@tauri-apps/api/menu/predefinedMenuItem";
import { acceleratorFor } from "./shortcuts";

/** What the native menu asks of the app. Ids are command ids, plus the extra ids the menu adds. */
export interface MenuHost {
  run: (id: string) => void;
  enabled: (id: string) => boolean;
  checked: (id: string) => boolean;
  /** True while a sheet or dialog is open. The menu then runs only the ids in OPEN_DURING_DIALOGS. */
  blocked: () => boolean;
}

type Predefined = PredefinedMenuItemOptions["item"];

const DEDUPE_MS = 300;
const handledAt = new Map<string, number>();

/** Records that the page handled a shortcut. The menu item for the same id then ignores its own action for a moment. */
export function markHandled(id: string): void {
  handledAt.set(id, Date.now());
}

function recentlyHandled(id: string): boolean {
  const time = handledAt.get(id);
  return time !== undefined && Date.now() - time < DEDUPE_MS;
}

/** Always enabled, so the host is never asked for their enabled state. */
const ALWAYS_ENABLED = new Set(["quit", "closeWindow", "checkUpdates", "shortcuts", "themeSystem", "themeLight", "themeDark"]);

/** The items that still run while a sheet or dialog is open. Quit and Close Window ask the app, which waits for a running write. */
const OPEN_DURING_DIALOGS = new Set(["quit", "closeWindow", "checkUpdates", "themeSystem", "themeLight", "themeDark"]);

interface Tracked {
  item: { setEnabled(enabled: boolean): Promise<void> };
  check: { setChecked(checked: boolean): Promise<void> } | null;
  watchEnabled: boolean;
  enabled?: boolean;
  checked?: boolean;
}

export async function buildNativeMenu(host: MenuHost): Promise<{ refresh: () => Promise<void> }> {
  const tracked = new Map<string, Tracked>();

  function track(id: string, item: Tracked["item"], check: Tracked["check"]): void {
    tracked.set(id, { item, check, watchEnabled: !ALWAYS_ENABLED.has(id) });
  }

  function run(id: string): void {
    if (recentlyHandled(id)) return;
    if (host.blocked() && !OPEN_DURING_DIALOGS.has(id)) return;
    host.run(id);
  }

  async function command(id: string, text: string, accelerator?: string): Promise<MenuItem> {
    const item = await MenuItem.new({
      id,
      text,
      accelerator: accelerator ?? acceleratorFor(id) ?? undefined,
      action: () => run(id),
    });
    track(id, item, null);
    return item;
  }

  // Undo and Redo go to the focused text field's own undo stack, not to the document history.
  async function editCommand(id: "undo" | "redo", text: string): Promise<MenuItem> {
    const item = await MenuItem.new({
      id,
      text,
      accelerator: acceleratorFor(id) ?? undefined,
      action: () => {
        if (recentlyHandled(id)) return;
        const focused = document.activeElement;
        if (focused instanceof Element && focused.matches("input,textarea,[contenteditable]")) {
          document.execCommand(id);
        } else if (!host.blocked()) {
          host.run(id);
        }
      },
    });
    track(id, item, null);
    return item;
  }

  async function check(id: string, text: string): Promise<CheckMenuItem> {
    const item = await CheckMenuItem.new({
      id,
      text,
      checked: false,
      accelerator: acceleratorFor(id) ?? undefined,
      action: () => run(id),
    });
    track(id, item, item);
    return item;
  }

  const predefined = (kind: Predefined) => PredefinedMenuItem.new({ item: kind });
  const separator = () => predefined("Separator");

  const vile = await Submenu.new({
    text: "vile",
    items: await Promise.all([
      predefined({ About: null }),
      command("checkUpdates", "Check for Updates…"),
      separator(),
      predefined("Services"),
      separator(),
      predefined("Hide"),
      predefined("HideOthers"),
      predefined("ShowAll"),
      separator(),
      command("quit", "Quit vile", "CmdOrCtrl+Q"),
    ]),
  });

  const file = await Submenu.new({
    text: "File",
    items: await Promise.all([
      command("open", "Open…"),
      command("openKeyboard", "Open from Keyboard…"),
      command("compareKeyboard", "Compare with Keyboard…"),
      command("writeKeyboard", "Write to Keyboard…"),
      separator(),
      command("save", "Save"),
      command("saveAs", "Save As…"),
      command("exportPng", "Export PNG…"),
      separator(),
      command("cleanJournals", "Clean Up Journals…"),
      separator(),
      command("closeWindow", "Close Window", "CmdOrCtrl+W"),
    ]),
  });

  const edit = await Submenu.new({
    text: "Edit",
    items: await Promise.all([
      editCommand("undo", "Undo"),
      editCommand("redo", "Redo"),
      separator(),
      predefined("Cut"),
      predefined("Copy"),
      predefined("Paste"),
      predefined("SelectAll"),
    ]),
  });

  const view = await Submenu.new({
    text: "View",
    items: await Promise.all([
      check("viewKeyboard", "Keyboard Layout"),
      check("viewMatrix", "Matrix"),
      separator(),
      check("themeSystem", "Theme: System"),
      check("themeLight", "Theme: Light"),
      check("themeDark", "Theme: Dark"),
      separator(),
      command("toggleInspector", "Show or Hide Inspector"),
      separator(),
      command("zoomIn", "Zoom In"),
      command("zoomOut", "Zoom Out"),
      command("zoomFit", "Fit Keyboard"),
      separator(),
      predefined("Fullscreen"),
    ]),
  });

  const go = await Submenu.new({
    text: "Go",
    items: await Promise.all([
      command("workspace1", "Keymap"),
      command("workspace2", "Combos"),
      command("workspace3", "Macros"),
      command("workspace4", "Tap Dances"),
      command("workspace5", "Key Overrides"),
      command("workspace6", "Alt Repeat"),
      separator(),
      command("nextRegion", "Next Area"),
      command("previousRegion", "Previous Area"),
      separator(),
      command("goToLayer", "Go to Layer…"),
      command("findKeycode", "Find Keycode"),
      command("palette", "Command Palette"),
    ]),
  });

  const windowMenu = await Submenu.new({
    text: "Window",
    items: await Promise.all([
      predefined("Minimize"),
      predefined("Maximize"),
      separator(),
      predefined("BringAllToFront"),
    ]),
  });

  const help = await Submenu.new({
    text: "Help",
    items: await Promise.all([command("shortcuts", "Keyboard Shortcuts")]),
  });

  const app = await Menu.new({ items: [vile, file, edit, view, go, windowMenu, help] });
  await app.setAsAppMenu();
  await windowMenu.setAsWindowsMenuForNSApp();
  await help.setAsHelpMenuForNSApp();

  return {
    async refresh() {
      for (const [id, entry] of tracked) {
        if (entry.watchEnabled) {
          // Undo and Redo stay enabled so a focused text field keeps its own undo.
          const enabled = (id === "undo" || id === "redo" || !host.blocked()) && host.enabled(id);
          if (enabled !== entry.enabled) {
            entry.enabled = enabled;
            await entry.item.setEnabled(enabled);
          }
        }
        if (entry.check) {
          const checked = host.checked(id);
          if (checked !== entry.checked) {
            entry.checked = checked;
            await entry.check.setChecked(checked);
          }
        }
      }
    },
  };
}
