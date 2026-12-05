// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Fake = {
  kind: string;
  options: Record<string, any>;
  setEnabled: ReturnType<typeof vi.fn>;
  setChecked: ReturnType<typeof vi.fn>;
  setAsAppMenu: ReturnType<typeof vi.fn>;
  setAsWindowsMenuForNSApp: ReturnType<typeof vi.fn>;
  setAsHelpMenuForNSApp: ReturnType<typeof vi.fn>;
};

const menu = vi.hoisted(() => {
  const created: Fake[] = [];
  const ctor = (kind: string) => ({
    new: vi.fn(async (options: Record<string, any>) => {
      const obj = {
        kind,
        options,
        setEnabled: vi.fn(async () => undefined),
        setChecked: vi.fn(async () => undefined),
        setAsAppMenu: vi.fn(async () => null),
        setAsWindowsMenuForNSApp: vi.fn(async () => undefined),
        setAsHelpMenuForNSApp: vi.fn(async () => undefined),
      };
      created.push(obj as Fake);
      return obj;
    }),
  });
  return {
    created,
    Menu: ctor("Menu"),
    Submenu: ctor("Submenu"),
    MenuItem: ctor("MenuItem"),
    CheckMenuItem: ctor("CheckMenuItem"),
    PredefinedMenuItem: ctor("PredefinedMenuItem"),
  };
});

vi.mock("@tauri-apps/api/menu", () => menu);

import { buildNativeMenu, markHandled, type MenuHost } from "./native-menu";

function host(overrides: Partial<MenuHost> = {}): MenuHost {
  return {
    run: vi.fn(),
    enabled: vi.fn(() => true),
    checked: vi.fn(() => false),
    blocked: vi.fn(() => false),
    ...overrides,
  };
}

/** The top-level Submenus, in the order they were given to Menu.new. */
function submenus(): Fake[] {
  const call = menu.Menu.new.mock.calls[0]?.[0] as { items: Fake[] } | undefined;
  return call?.items ?? [];
}

/** The item with this id, searched in every submenu. */
function itemById(id: string): Fake {
  const found = menu.created.find((obj) => obj.options.id === id);
  if (!found) throw new Error(`No menu item ${id}`);
  return found;
}

beforeEach(() => {
  vi.clearAllMocks();
  menu.created.length = 0;
  vi.spyOn(Date, "now").mockReturnValue(1_000_000);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("native menu structure", () => {
  it("builds the seven submenus in order with their texts", async () => {
    await buildNativeMenu(host());
    const texts = submenus().map((sub) => sub.options.text);
    expect(texts).toEqual(["vile", "File", "Edit", "View", "Go", "Window", "Help"]);
    expect(menu.Menu.new).toHaveBeenCalledTimes(1);
    const app = menu.created.find((obj) => obj.kind === "Menu");
    expect(app?.setAsAppMenu).toHaveBeenCalledTimes(1);
  });

  it("gives the registry accelerators and the fixed quit and close accelerators", async () => {
    await buildNativeMenu(host());
    expect(itemById("save").options.accelerator).toBe("CmdOrCtrl+S");
    expect(itemById("saveAs").options.accelerator).toBe("CmdOrCtrl+Shift+S");
    expect(itemById("nextRegion").options.accelerator).toBe("Ctrl+Tab");
    expect(itemById("workspace1").options.accelerator).toBe("CmdOrCtrl+1");
    expect(itemById("shortcuts").options.accelerator).toBe("CmdOrCtrl+/");
    expect(itemById("quit").options.accelerator).toBe("CmdOrCtrl+Q");
    expect(itemById("closeWindow").options.accelerator).toBe("CmdOrCtrl+W");
  });

  it("gives the Window and Help submenus their NSApp calls", async () => {
    await buildNativeMenu(host());
    const windowMenu = submenus().find((sub) => sub.options.text === "Window");
    const helpMenu = submenus().find((sub) => sub.options.text === "Help");
    expect(windowMenu?.setAsWindowsMenuForNSApp).toHaveBeenCalledTimes(1);
    expect(helpMenu?.setAsHelpMenuForNSApp).toHaveBeenCalledTimes(1);
  });
});

describe("native menu actions", () => {
  it("runs the host for an item's id", async () => {
    const h = host();
    await buildNativeMenu(h);
    itemById("palette").options.action();
    expect(h.run).toHaveBeenCalledWith("palette");
  });

  it("ignores a menu action for a shortcut the page handled within 300 ms", async () => {
    const h = host();
    await buildNativeMenu(h);
    markHandled("save");
    vi.mocked(Date.now).mockReturnValue(1_000_100);
    itemById("save").options.action();
    expect(h.run).not.toHaveBeenCalled();
    vi.mocked(Date.now).mockReturnValue(1_000_400);
    itemById("save").options.action();
    expect(h.run).toHaveBeenCalledWith("save");
  });

  it("sends Undo to document.execCommand when a text field has focus", async () => {
    const h = host();
    const execCommand = vi.fn(() => true);
    Object.defineProperty(document, "execCommand", { value: execCommand, configurable: true, writable: true });
    const input = document.createElement("input");
    document.body.append(input);
    input.focus();
    try {
      await buildNativeMenu(h);
      itemById("undo").options.action();
      expect(execCommand).toHaveBeenCalledWith("undo");
      expect(h.run).not.toHaveBeenCalled();
    } finally {
      input.remove();
      Reflect.deleteProperty(document, "execCommand");
    }
  });
});

describe("native menu refresh", () => {
  it("sets enabled only for items whose value changed", async () => {
    let undoEnabled = true;
    const h = host({ enabled: vi.fn((id: string) => (id === "undo" ? undoEnabled : true)) });
    const built = await buildNativeMenu(h);

    await built.refresh();
    const undo = itemById("undo");
    expect(undo.setEnabled).toHaveBeenCalledWith(true);

    undo.setEnabled.mockClear();
    await built.refresh();
    expect(undo.setEnabled).not.toHaveBeenCalled();

    undoEnabled = false;
    await built.refresh();
    expect(undo.setEnabled).toHaveBeenCalledTimes(1);
    expect(undo.setEnabled).toHaveBeenCalledWith(false);
  });

  it("sets checked on the view and theme check items", async () => {
    const h = host({ checked: vi.fn((id: string) => id === "viewMatrix") });
    const built = await buildNativeMenu(h);
    await built.refresh();
    expect(itemById("viewMatrix").setChecked).toHaveBeenCalledWith(true);
    expect(itemById("viewKeyboard").setChecked).toHaveBeenCalledWith(false);
  });

  it("does not ask the host for the always-enabled items", async () => {
    const h = host();
    const built = await buildNativeMenu(h);
    await built.refresh();
    const asked = vi.mocked(h.enabled).mock.calls.map(([id]) => id);
    for (const id of ["quit", "closeWindow", "checkUpdates", "shortcuts", "themeSystem", "themeLight", "themeDark"]) {
      expect(asked).not.toContain(id);
    }
  });
});

describe("native menu while a dialog is open", () => {
  it("runs only quit, close window, update checks and themes", async () => {
    const h = host({ blocked: vi.fn(() => true) });
    await buildNativeMenu(h);
    for (const id of ["open", "writeKeyboard", "cleanJournals", "palette", "shortcuts", "workspace1"]) {
      itemById(id).options.action();
    }
    expect(h.run).not.toHaveBeenCalled();
    for (const id of ["quit", "closeWindow", "themeDark"]) itemById(id).options.action();
    expect(vi.mocked(h.run).mock.calls.map(([id]) => id)).toEqual(["quit", "closeWindow", "themeDark"]);
  });

  it("does not send Undo to the host outside a text field", async () => {
    const h = host({ blocked: vi.fn(() => true) });
    await buildNativeMenu(h);
    (document.activeElement as HTMLElement | null)?.blur();
    itemById("undo").options.action();
    expect(h.run).not.toHaveBeenCalled();
  });

  it("disables the blocked items and leaves Undo and Redo to the host", async () => {
    const h = host({ blocked: vi.fn(() => true) });
    const built = await buildNativeMenu(h);
    await built.refresh();
    expect(itemById("save").setEnabled).toHaveBeenCalledWith(false);
    expect(itemById("open").setEnabled).toHaveBeenCalledWith(false);
    expect(itemById("undo").setEnabled).toHaveBeenCalledWith(true);
    expect(itemById("redo").setEnabled).toHaveBeenCalledWith(true);
  });
});
