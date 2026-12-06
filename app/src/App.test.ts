// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount, tick } from "svelte";
import App from "./App.svelte";
import { notify, ui } from "./lib/state.svelte";
import type { ViewModel, KeycodeView, SearchHitDto, DeviceDto } from "./lib/types";
const fake = vi.hoisted(() => ({
  getView: vi.fn(),
  applyOp: vi.fn(),
  save: vi.fn(),
  saveAsDialog: vi.fn(),
  exportLayers: vi.fn(),
  openDialog: vi.fn(),
  undo: vi.fn(),
  redo: vi.fn(),
  searchKeycodes: vi.fn(),
  resolveKeycode: vi.fn(),
  keycodeView: vi.fn(),
  composeKeycode: vi.fn(),
  macroUsage: vi.fn(),
  refreshDefinition: vi.fn(),
  smokeReport: vi.fn(),
  closeWindow: vi.fn(),
  setDiffBase: vi.fn(),
  listDevices: vi.fn(),
  openDevice: vi.fn(),
  compareDevice: vi.fn(),
  applyReview: vi.fn(),
  applyApprove: vi.fn(),
  listJournals: vi.fn(),
  trashJournals: vi.fn(),
}));
const renderSheet = vi.hoisted(() => vi.fn());
// jsdom has no ResizeObserver. The floating picker observes board and workspace size.
vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
vi.mock("./lib/layer-export", () => ({ renderLayerSheet: renderSheet }));
vi.mock("./lib/api", () => ({ api: fake, errorText: (e: unknown) => String(e) }));
const events = vi.hoisted(() => ({ handlers: new Map<string, (event: { payload: unknown }) => void>() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, handler: (event: { payload: unknown }) => void) => {
    events.handlers.set(name, handler);
    return Promise.resolve(() => {});
  },
}));
// The native menu is only built inside Tauri. jsdom has no Tauri runtime, so the constructors must stay unused.
const menuApi = vi.hoisted(() => {
  const ctor = () => ({
    new: vi.fn(async () => ({
      setAsAppMenu: vi.fn(async () => null),
      setEnabled: vi.fn(async () => undefined),
      setChecked: vi.fn(async () => undefined),
      setAsWindowsMenuForNSApp: vi.fn(async () => undefined),
      setAsHelpMenuForNSApp: vi.fn(async () => undefined),
    })),
  });
  return { Menu: ctor(), Submenu: ctor(), MenuItem: ctor(), CheckMenuItem: ctor(), PredefinedMenuItem: ctor() };
});
vi.mock("@tauri-apps/api/menu", () => menuApi);
let app: ReturnType<typeof mount> | undefined;
async function settle() {
  for (let i = 0; i < 5; i++) {
    await Promise.resolve();
    await tick();
  }
}
const key: KeycodeView = {
  code: 4,
  wire: "KC_A",
  label: "A",
  description: "A",
  tooltip: "Send A to the host.",
  category: "Basic",
  parts: { kind: "tap", base: 4, wrapMods: 0, hold: { kind: "none" } },
};
function view(): ViewModel {
  return {
    revision: 1,
    path: "/test/layout.vil",
    uid: "9007199254740993",
    dirty: true,
    canUndo: true,
    canRedo: false,
    layerCount: 1,
    board: {
      id: "matrix",
      name: "Matrix grid",
      canMirror: false,
      encoderIndices: null,
      keys: [
        { id: "r0c0", row: 0, col: 0, x: 0, y: 0, w: 1, h: 1 },
        { id: "r0c1", row: 0, col: 1, x: 1, y: 0, w: 1, h: 1 },
      ],
    },
    layers: [
      [
        {
          id: "r0c0",
          wire: key.wire,
          label: key.label,
          kind: "basic",
          changed: false,
          path: "layout[0][0][0]",
          code: 4,
          description: "A",
          tooltip: "Send A to the host.",
          previous: "KC_A",
        },
        {
          id: "r0c1",
          wire: key.wire,
          label: key.label,
          kind: "basic",
          changed: false,
          path: "layout[0][0][1]",
          code: 4,
          description: "A",
          tooltip: "Send A to the host.",
          previous: "KC_A",
        },
      ],
    ],
    diff: [],
    diffBase: "disk",
    baseline: {
      keycodes: {},
      combos: [{ index: 0, keys: ["KC_NO", "KC_NO", "KC_NO", "KC_NO"], output: "KC_ESCAPE", outputLabel: "Esc" }],
      macros: [],
      tapDances: [],
      keyOverrides: [],
      altRepeatKeys: [],
      names: { layers: {}, macros: {}, combos: {} },
    },
    story: null,
    slotUses: [],
    clipboard: null,
    warnings: [],
    combos: [
      {
        index: 0,
        keys: ["KC_NO", "KC_NO", "KC_NO", "KC_NO"],
        output: "KC_ESCAPE",
        outputLabel: "Esc",
      },
    ],
    macros: [],
    tapDances: [],
    keyOverrides: [],
    altRepeatKeys: [],
    names: { layers: {}, macros: {}, combos: {} },
    keycodes: {
      "layout[0][0][0]": key,
      "layout[0][0][1]": key,
      "combo[0][0]": { ...key, code: 0, wire: "KC_NO" },
      "combo[0][1]": { ...key, code: 0, wire: "KC_NO" },
      "combo[0][2]": { ...key, code: 0, wire: "KC_NO" },
      "combo[0][3]": { ...key, code: 0, wire: "KC_NO" },
      "combo[0][4]": { ...key, code: 41, wire: "KC_ESCAPE" },
    },
    pendingDiff: [],
    macroBytes: 0,
    macroCapacity: null,
    geometrySource: "matrix",
    keyboard: null,
  };
}
const primary = () => document.querySelector<HTMLButtonElement>(".changes-sheet .sheet-primary")!;
function button(text: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find((b) =>
    b.textContent?.trim().startsWith(text),
  );
  if (!found) throw new Error(`Button missing: ${text}`);
  return found;
}
function pointer(target: EventTarget, type: string, x = 10, y = 10, id = 1): void {
  const event = new MouseEvent(type, { bubbles: true, button: 0, clientX: x, clientY: y });
  Object.defineProperty(event, "pointerId", { value: id });
  target.dispatchEvent(event);
}
function fieldButton(label: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find((b) =>
    b.getAttribute("aria-label")?.startsWith(`${label}:`),
  );
  if (!found) throw new Error(`Field missing: ${label}`);
  return found;
}
// Export and other file commands live in the Commands palette, not the toolbar.
async function runCommand(title: string): Promise<void> {
  button("Commands").click();
  await settle();
  button(title).click();
  await settle();
}
// The keycode picker toggles off when the same category opens again, so open it only when closed.
function openPicker(): void {
  if (!document.querySelector(".tiles")) window.dispatchEvent(new Event("canvas-find-key"));
}
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.removeItem("vile.boardView");
  ui.view = null;
  ui.layer = 0;
  ui.cursor = "";
  ui.selection = [];
  ui.inspectorPaths = [];
  ui.mode = "normal";
  ui.drafts = {};
  ui.panel = "combos";
  ui.revealSlot = null;
  ui.comboEditing = null;
  ui.baseTarget = false;
  ui.sideVisible = true;
  ui.draftMacro = null;
  ui.revealMacro = null;
  ui.swapMark = null;
  fake.getView.mockResolvedValue(view());
  fake.searchKeycodes.mockResolvedValue([
    {
      name: "KC_A",
      insert: "KC_A",
      label: "A",
      pickerLabel: "A",
      summary: "Letter",
      pickerGroup: "Letters",
      complete: true,
      category: "Basic",
      description: "A",
      code: 4,
      group: "basic",
      matched: "KC_A",
    } satisfies SearchHitDto,
  ]);
  fake.keycodeView.mockResolvedValue(key);
  fake.composeKeycode.mockResolvedValue(key);
  fake.macroUsage.mockResolvedValue({ bytes: 0, actionBytes: [] });
  fake.refreshDefinition.mockRejectedValue("No device");
  fake.smokeReport.mockResolvedValue(undefined);
  fake.save.mockResolvedValue({ ...view(), dirty: false, revision: 2 });
  fake.applyOp.mockResolvedValue({ ...view(), revision: 2 });
  renderSheet.mockResolvedValue({ png: new Uint8Array([137, 80, 78, 71]), layerCount: 3 });
  fake.exportLayers.mockResolvedValue("/test/layout-layers.png");
});
afterEach(async () => {
  if (app) await unmount(app);
  app = undefined;
  document.body.innerHTML = "";
});
describe("desktop editing workflow", () => {
  it("shows the file name from a Windows path", async () => {
    const windowsView = view();
    windowsView.path = "C:\\Users\\example\\layout.vil";
    fake.getView.mockResolvedValue(windowsView);
    app = mount(App, { target: document.body });
    await settle();
    expect(document.querySelector(".document-title")?.textContent).toContain("layout.vil");
    expect(document.querySelector(".document-title")?.textContent).not.toContain("C:\\Users");
  });

  it("shows only definition-confirmed knob bindings and keeps unknown slots accessible", async () => {
    const known = view();
    known.board = { ...known.board!, encoderIndices: [1] };
    for (const encoder of [0, 1]) {
      for (const direction of [0, 1]) {
        known.keycodes[`encoder_layout[0][${encoder}][${direction}]`] = key;
      }
    }
    fake.getView.mockResolvedValue(known);
    app = mount(App, { target: document.body });
    await settle();
    expect(document.body.textContent).toContain("Knob 2 clockwise");
    expect(document.body.textContent).toContain("Knob 2 counterclockwise");
    expect(document.body.textContent).not.toContain("Knob 1 clockwise");
    // Index 0 is counterclockwise (vial-qmk vial.c 133, 136) and listed first.
    const text = document.body.textContent ?? "";
    expect(text.indexOf("Knob 2 counterclockwise")).toBeLessThan(text.indexOf("Knob 2 clockwise"));
    await unmount(app);
    app = undefined;

    const unknown = view();
    for (const encoder of [0, 1]) {
      for (const direction of [0, 1]) {
        unknown.keycodes[`encoder_layout[0][${encoder}][${direction}]`] = key;
      }
    }
    fake.getView.mockResolvedValue(unknown);
    app = mount(App, { target: document.body });
    await settle();
    expect(document.body.textContent).toContain("Knob 1 clockwise");
    expect(document.body.textContent).toContain("these encoder bindings are not confirmed");
  });

  it("hides firmware encoder bindings when a known definition selects no knobs", async () => {
    const noKnobs = view();
    noKnobs.board = { ...noKnobs.board!, encoderIndices: [] };
    noKnobs.keycodes["encoder_layout[0][0][0]"] = key;
    noKnobs.keycodes["encoder_layout[0][0][1]"] = key;
    fake.getView.mockResolvedValue(noKnobs);
    app = mount(App, { target: document.body });
    await settle();
    expect(document.body.textContent).not.toContain("Knobs");
  });

  it("exports the complete view without changing the current layer, selection or document", async () => {
    app = mount(App, { target: document.body });
    await settle();
    ui.selection = ["r0c0"];
    const original = ui.view;
    await runCommand("Export PNG");
    expect(renderSheet).toHaveBeenCalledWith(original);
    expect(fake.exportLayers).toHaveBeenCalledWith(new Uint8Array([137, 80, 78, 71]), 1);
    expect(ui.message).toBe("Exported 3 layers to /test/layout-layers.png");
    expect(ui.view).toBe(original);
    expect(ui.selection).toEqual(["r0c0"]);
    expect(fake.save).not.toHaveBeenCalled();
    expect(fake.applyOp).not.toHaveBeenCalled();
  });

  it("reports a canceled or failed PNG save and allows a retry", async () => {
    fake.exportLayers.mockResolvedValueOnce(null).mockRejectedValueOnce("Disk full");
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Export PNG");
    expect(ui.message).toBe("PNG export canceled");
    button("Commands").click();
    await settle();
    expect(button("Export PNG").disabled).toBe(false);
    await runCommand("Export PNG");
    expect(ui.message).toBe("Disk full");
    button("Commands").click();
    await settle();
    expect(button("Export PNG").disabled).toBe(false);
    expect(ui.view?.dirty).toBe(true);
  });

  it("reports a layer rendering failure before opening the native save dialog", async () => {
    renderSheet.mockRejectedValueOnce(new Error("No layers to export"));
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Export PNG");
    expect(ui.message).toContain("No layers to export");
    expect(fake.exportLayers).not.toHaveBeenCalled();
    button("Commands").click();
    await settle();
    expect(button("Export PNG").disabled).toBe(false);
  });

  it("makes a completed board background click clear the same targets as Escape", async () => {
    app = mount(App, { target: document.body });
    await settle();
    ui.selection = ["r0c0"];
    ui.cursor = "r0c0";
    ui.inspectorPaths = ["combo[0][4]"];
    ui.baseTarget = true;
    ui.comboEditing = 0;
    ui.swapMark = [{ layer: 0, key: "r0c0" }];
    ui.drafts = { "0": true };
    ui.draftMacro = 0;
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    const afterEscape = {
      selection: [...ui.selection],
      paths: [...ui.inspectorPaths],
      base: ui.baseTarget,
      combo: ui.comboEditing,
      swap: ui.swapMark,
      cursor: ui.cursor,
    };
    ui.selection = ["r0c0"];
    ui.cursor = "r0c0";
    ui.inspectorPaths = ["combo[0][4]"];
    ui.baseTarget = true;
    ui.comboEditing = 0;
    ui.swapMark = [{ layer: 0, key: "r0c0" }];
    const background = document.querySelector("main.board")!;
    pointer(background, "pointerdown");
    pointer(background, "pointerup");
    expect({
      selection: ui.selection,
      paths: ui.inspectorPaths,
      base: ui.baseTarget,
      combo: ui.comboEditing,
      swap: ui.swapMark,
      cursor: ui.cursor,
    }).toEqual(afterEscape);
    expect(ui.drafts).toEqual({ "0": true });
    expect(ui.draftMacro).toBe(0);
    expect(fake.applyOp).not.toHaveBeenCalled();
  });
  it("keeps selection through board controls, drag, and canceled background gestures", async () => {
    app = mount(App, { target: document.body });
    await settle();
    ui.selection = ["r0c0"];
    const background = document.querySelector("main.board")!;
    const control = button("Keymap");
    pointer(control, "pointerdown");
    pointer(control, "pointerup");
    control.click();
    expect(ui.selection).toEqual(["r0c0"]);
    pointer(background, "pointerdown", 10, 10);
    pointer(background, "pointermove", 40, 10);
    pointer(background, "pointerup", 40, 10);
    expect(ui.selection).toEqual(["r0c0"]);
    pointer(background, "pointerdown");
    pointer(background, "pointerup", 10, 10, 2);
    expect(ui.selection).toEqual(["r0c0"]);
    pointer(background, "pointercancel");
    pointer(background, "pointerup");
    expect(ui.selection).toEqual(["r0c0"]);
    pointer(background, "pointerdown", 10, 10);
    pointer(background, "pointerup", 30, 10);
    expect(ui.selection).toEqual(["r0c0"]);
  });
  it("dismisses blank application areas without clearing control or field interactions", async () => {
    app = mount(App, { target: document.body });
    await settle();
    for (const selector of [
      "header .spacer",
      "div.layers",
      "aside",
    ]) {
      ui.selection = ["r0c0"];
      ui.swapMark = [{ layer: 0, key: "r0c0" }];
      ui.baseTarget = true;
      ui.comboEditing = 0;
      const area = document.querySelector(selector)!;
      pointer(area, "pointerdown");
      pointer(area, "pointerup");
      expect(ui.selection, selector).toEqual([]);
      expect(ui.swapMark, selector).toBeNull();
      expect(ui.baseTarget, selector).toBe(false);
      expect(ui.comboEditing, selector).toBeNull();
    }
    openPicker();
    await settle();
    const picker = document.querySelector<HTMLElement>(".picker")!;
    Object.defineProperties(picker, {
      offsetWidth: { configurable: true, value: 100 },
      clientWidth: { configurable: true, value: 90 },
      getBoundingClientRect: {
        configurable: true,
        value: () => ({ left: 0, top: 0 }),
      },
    });
    ui.selection = ["r0c0"];
    pointer(picker, "pointerdown", 95, 10);
    pointer(picker, "pointerup", 95, 10);
    expect(ui.selection).toEqual(["r0c0"]);
    ui.selection = ["r0c0"];
    await settle();
    const value = document.querySelector(".inspector")!;
    pointer(value, "pointerdown");
    pointer(value, "pointerup");
    expect(ui.selection).toEqual(["r0c0"]);
    const control = button("Keymap");
    pointer(control, "pointerdown");
    pointer(control, "pointerup");
    control.click();
    expect(ui.selection).toEqual(["r0c0"]);
    expect(fake.applyOp).not.toHaveBeenCalled();
    button("Review & save").click();
    await settle();
    const toast = document.querySelector(".toast")!;
    pointer(toast, "pointerdown");
    pointer(toast, "pointerup");
    expect(document.querySelector('[aria-label="Review changes before save"]')).not.toBeNull();
  });
  it("shows status messages in a toast that fades, and keeps failures until dismissed", async () => {
    vi.useFakeTimers();
    try {
      app = mount(App, { target: document.body });
      await settle();
      const toast = document.querySelector(".toast")!;
      expect(toast.getAttribute("role")).toBe("status");
      expect(toast.getAttribute("aria-live")).toBe("polite");
      notify("Updated");
      await tick();
      expect(toast.textContent).toContain("Updated");
      expect(toast.classList.contains("shown")).toBe(true);
      vi.advanceTimersByTime(3000);
      await tick();
      expect(toast.classList.contains("shown")).toBe(false);
      notify("Disk full", true);
      await tick();
      vi.advanceTimersByTime(10000);
      await tick();
      expect(toast.classList.contains("shown")).toBe(true);
      button("Dismiss").click();
      await tick();
      expect(toast.classList.contains("shown")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
  it("offers a toast action that jumps to what the message names", async () => {
    app = mount(App, { target: document.body });
    await settle();
    notify("Cleared macro 2", false, { label: "Show", jump: { kind: "keys", layer: 7, keyIds: ["r4c0"] } });
    await tick();
    expect(document.querySelector(".toast")!.textContent).toContain("Cleared macro 2");
    button("Show").click();
    await tick();
    await tick();
    expect(ui.layer).toBe(7);
    expect(ui.selection).toEqual(["r4c0"]);
    notify("Plain");
    await tick();
    expect(document.querySelector(".toast-action")).toBeNull();
  });

  it("runs a toast action and keeps a sticky message until it is dismissed", async () => {
    vi.useFakeTimers();
    try {
      app = mount(App, { target: document.body });
      await settle();
      const run = vi.fn();
      notify("vile 0.4.1 is ready", false, { label: "Restart to update", run }, "", true);
      await tick();
      const toast = document.querySelector(".toast")!;
      vi.advanceTimersByTime(10000);
      await tick();
      expect(toast.classList.contains("shown")).toBe(true);
      button("Dismiss").click();
      await tick();
      expect(toast.classList.contains("shown")).toBe(false);
      notify("vile 0.4.1 is ready", false, { label: "Restart to update", run }, "", true);
      await tick();
      button("Restart to update").click();
      await tick();
      expect(run).toHaveBeenCalledOnce();
      expect(toast.classList.contains("shown")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not swap a key when the pointer lands in its visible gutter", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const svg = document.querySelector("svg.keyboard")!;
    Object.assign(svg, {
      getScreenCTM: () => ({ inverse: () => ({}) }),
      setPointerCapture: vi.fn(),
      releasePointerCapture: vi.fn(),
      hasPointerCapture: () => true,
    });
    Object.defineProperty(globalThis, "DOMPoint", {
      configurable: true,
      value: class {
        constructor(
          public x: number,
          public y: number,
        ) {}
        matrixTransform() {
          return this;
        }
      },
    });
    ui.selection = ["r0c0"];
    ui.swapMark = [{ layer: 0, key: "r0c0" }];
    pointer(svg, "pointerdown", 61, 30);
    pointer(svg, "pointerup", 61, 30);
    await settle();
    expect(ui.swapMark).toBeNull();
    expect(ui.selection).toEqual([]);
    expect(fake.applyOp).not.toHaveBeenCalled();
  });
  it("dismisses the context menu on an outside control click without canceling that control", async () => {
    app = mount(App, { target: document.body });
    await settle();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    await settle();
    expect(document.querySelector('[role="menu"]')).not.toBeNull();
    button("Keymap").click();
    await settle();
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(button("Keymap").getAttribute("aria-selected")).toBe("true");
  });
  it("selects one key and Shift-click adds another", async () => {
    app = mount(App, { target: document.body });
    await settle();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    document
      .querySelector('[data-key-id="r0c1"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
    await settle();
    expect(ui.selection).toEqual(["r0c0", "r0c1"]);
    expect(document.querySelector(".inspector")?.textContent).toContain("2 keys selected");
  });
  it("Shift-click on a selected key removes it", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const key = (id: string, shiftKey = false) =>
      document
        .querySelector(`[data-key-id="${id}"]`)!
        .dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey }));
    key("r0c0");
    key("r0c1", true);
    key("r0c1", true);
    await settle();
    expect(ui.selection).toEqual(["r0c0"]);
    key("r0c0", true);
    await settle();
    expect(ui.selection).toEqual([]);
  });
  it("Ctrl-click toggles a key off macOS", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const key = (id: string, ctrlKey = false) =>
      document
        .querySelector(`[data-key-id="${id}"]`)!
        .dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey }));
    key("r0c0");
    key("r0c1", true);
    await settle();
    expect(ui.selection).toEqual(["r0c0", "r0c1"]);
    key("r0c1", true);
    await settle();
    expect(ui.selection).toEqual(["r0c0"]);
  });
  it("a marquee moves the cursor to the first selected key", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const svg = document.querySelector("svg.keyboard")!;
    Object.assign(svg, {
      getScreenCTM: () => ({ inverse: () => ({}) }),
      setPointerCapture: vi.fn(),
      releasePointerCapture: vi.fn(),
      hasPointerCapture: () => true,
    });
    Object.defineProperty(globalThis, "DOMPoint", {
      configurable: true,
      value: class {
        constructor(
          public x: number,
          public y: number,
        ) {}
        matrixTransform() {
          return this;
        }
      },
    });
    document
      .querySelector('[data-key-id="r0c1"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(ui.selection).toEqual(["r0c1"]);
    // Client pixels map 1:1 to SVG units times 60: this rectangle covers only the centre of r0c0.
    pointer(svg, "pointerdown", -30, -30);
    pointer(svg, "pointerup", 60, 30);
    await settle();
    expect(ui.selection).toEqual(["r0c0"]);
    expect(ui.cursor).toBe("r0c0");
  });
  it("zooms the keymap board from the caption controls and remembers the level", async () => {
    localStorage.removeItem("vile.boardZoom");
    app = mount(App, { target: document.body });
    await settle();
    const level = () => document.querySelector<HTMLButtonElement>(".zoom-level")!;
    expect(level().textContent).toBe("Fit");
    document.querySelector<HTMLButtonElement>('button[aria-label="Zoom in"]')!.click();
    await settle();
    expect(level().textContent).toBe("110%");
    expect(Number(localStorage.getItem("vile.boardZoom"))).toBeCloseTo(1.1);
    level().click();
    await settle();
    expect(level().textContent).toBe("Fit");
    expect(localStorage.getItem("vile.boardZoom")).toBe("fit");
  });
  it("keeps the Keymap inspector as a floating card that collapses and remembers it", async () => {
    const width = window.innerWidth;
    try {
      for (const innerWidth of [1440, 760]) {
        localStorage.removeItem("vile.inspectorCollapsed");
        window.innerWidth = innerWidth;
        app = mount(App, { target: document.body });
        await settle();
        const card = () => document.querySelector("aside")!;
        const toggle = () => document.querySelector<HTMLButtonElement>(".inspector-toggle")!;
        // The card reserves no room on the board or the picker bar, expanded or collapsed.
        const reserved = () => ({
          paddingRight: document.querySelector<HTMLElement>(".keyboard-viewport")!.style.paddingRight,
          paddingTop: document.querySelector<HTMLElement>(".keyboard-viewport")!.style.paddingTop,
          pickerRight: document.querySelector<HTMLElement>(".floating-picker-host")!.style.right,
        });
        const noReserve = { paddingRight: "", paddingTop: "", pickerRight: "" };
        expect(card().classList).toContain("floating-card");
        expect(toggle().getAttribute("aria-expanded")).toBe("true");
        expect(reserved()).toEqual(noReserve);
        toggle().click();
        await settle();
        expect(card().classList).toContain("collapsed");
        expect(reserved()).toEqual(noReserve);
        expect(toggle().getAttribute("aria-expanded")).toBe("false");
        expect(toggle().getAttribute("aria-label")).toBe("Show inspector");
        expect(localStorage.getItem("vile.inspectorCollapsed")).toBe("true");
        toggle().click();
        await settle();
        expect(card().classList).not.toContain("collapsed");
        expect(localStorage.getItem("vile.inspectorCollapsed")).toBe("false");
        if (app) await unmount(app);
        app = undefined;
        document.body.innerHTML = "";
      }
    } finally {
      window.innerWidth = width;
      localStorage.removeItem("vile.inspectorCollapsed");
    }
  });
  it("requires diff review before saving", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Review & save").click();
    await settle();
    expect(fake.save).not.toHaveBeenCalled();
    expect(document.querySelector('[aria-label="Review changes before save"]')).not.toBeNull();
    primary().click();
    await settle();
    expect(fake.save).toHaveBeenCalledOnce();
  });
  it("uses a base patch when the inspector base slot is active", async () => {
    app = mount(App, { target: document.body });
    await settle();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    document.querySelector<HTMLButtonElement>(".inspector .control button")!.click();
    await settle();
    document.querySelector<HTMLButtonElement>(".tiles .tile")!.click();
    await settle();
    expect(fake.applyOp).toHaveBeenCalledWith({
      type: "patchFields",
      paths: ["layout[0][0][0]"],
      patch: { base: 4 },
    });
  });
  it("keeps selection across board views and navigates the displayed matrix", async () => {
    const model = view();
    // Electrically adjacent keys sit on opposite sides in the physical definition.
    model.board!.keys[1]!.x = -2;
    fake.getView.mockResolvedValue(model);
    app = mount(App, { target: document.body });
    await settle();
    ui.cursor = "r0c0";
    ui.selection = ["r0c0"];
    await settle();
    button("Matrix").click();
    await settle();
    expect(ui.selection).toEqual(["r0c0"]);
    expect(localStorage.getItem("vile.boardView")).toBe("matrix");
    expect(document.querySelector('svg[aria-label="Matrix layer"]')).not.toBeNull();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await settle();
    expect(ui.selection).toEqual(["r0c1"]);
    button("Keyboard").click();
    await settle();
    expect(ui.selection).toEqual(["r0c1"]);
    expect(localStorage.getItem("vile.boardView")).toBe("keyboard");
    expect(fake.applyOp).not.toHaveBeenCalled();
  });
  it("Shift+arrows select a range from the anchor, and plain arrows reset it", async () => {
    app = mount(App, { target: document.body });
    await settle();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(ui.anchor).toBe("r0c0");
    const arrow = (key: string, shiftKey = false) =>
      window.dispatchEvent(new KeyboardEvent("keydown", { key, shiftKey, bubbles: true }));
    arrow("ArrowRight", true);
    await settle();
    expect(ui.cursor).toBe("r0c1");
    expect(ui.anchor).toBe("r0c0");
    expect(ui.selection).toEqual(["r0c0", "r0c1"]);
    arrow("ArrowLeft", true);
    await settle();
    expect(ui.selection).toEqual(["r0c0"]);
    arrow("ArrowRight", true);
    arrow("ArrowLeft");
    await settle();
    expect(ui.cursor).toBe("r0c0");
    expect(ui.anchor).toBe("r0c0");
    expect(ui.selection).toEqual(["r0c0"]);
  });
  it("edits combo triggers by code without changing its output", async () => {
    app = mount(App, { target: document.body });
    await settle();
    ui.comboEditing = 0;
    document
      .querySelector('[data-key-id="r0c1"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(fake.applyOp).toHaveBeenCalledWith({
      type: "setCombo",
      index: 0,
      keys: ["KC_A", "KC_NO", "KC_NO", "KC_NO"],
      output: "KC_ESCAPE",
    });
  });
  it("stops editing combo triggers when the keymap is chosen again", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Combos").click();
    await settle();
    button("Choose triggers on board").click();
    await settle();
    expect(ui.comboEditing).toBe(0);
    button("Keymap").click();
    await settle();
    expect(ui.comboEditing).toBeNull();
    document
      .querySelector('[data-key-id="r0c1"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(ui.selection).toEqual(["r0c1"]);
    expect(fake.applyOp).not.toHaveBeenCalled();
  });
  it("lets Enter activate focused controls while SVG keys retain their own Enter action", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const combos = button("Combos");
    combos.focus();
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    combos.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(false);
    expect(ui.mode).toBe("normal");
    combos.click(); // jsdom does not synthesize native button activation from Enter.
    await settle();
    expect(ui.panel).toBe("combos");
    const boardKey = document.querySelector<SVGGElement>('[data-key-id="r0c0"]')!;
    boardKey.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(ui.mode).toBe("insert");
  });
  it("blocks board shortcuts in the context menu and activates its focused command", async () => {
    app = mount(App, { target: document.body });
    await settle();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    await settle();
    const item = document.querySelector<HTMLButtonElement>('[role="menu"] [role="menuitem"]')!;
    expect(item.textContent).toContain("Clear keys");
    expect(document.activeElement).toBe(item);
    item.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true }));
    item.dispatchEvent(new KeyboardEvent("keydown", { key: "x", metaKey: true, bubbles: true }));
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    item.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(false);
    item.click(); // jsdom does not synthesize native button activation from Enter.
    await settle();
    expect(fake.applyOp).toHaveBeenCalledWith({
      type: "clearKeys",
      layer: 0,
      keys: ["r0c0"],
    });
    expect(document.querySelector('[role="menu"]')).toBeNull();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    await settle();
    const first = document.querySelector<HTMLButtonElement>('[role="menu"] [role="menuitem"]')!;
    first.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, bubbles: true, cancelable: true }),
    );
    expect(document.activeElement?.textContent).toContain("Cancel");
    document.activeElement!.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
    await settle();
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });
  it("does not assign to a field after changing panels or hiding the panel", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Combos").click();
    await settle();
    fieldButton("Trigger 1").click();
    await settle();
    button("Macros").click();
    await settle();
    openPicker();
    await settle();
    document.querySelector<HTMLButtonElement>(".tiles .tile")!.click();
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    button("Combos").click();
    await settle();
    fieldButton("Trigger 1").click();
    await settle();
    button("Keymap").click();
    await settle();
    openPicker();
    await settle();
    document.querySelector<HTMLButtonElement>(".tiles .tile")!.click();
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
  });
  it("requires a selected combo output while collecting triggers", async () => {
    app = mount(App, { target: document.body });
    await settle();
    ui.comboEditing = 0;
    openPicker();
    await settle();
    document.querySelector<HTMLButtonElement>(".tiles .tile")!.click();
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.message).toContain("output field");
  });
  it("keeps review open after a save error and checks the refreshed revision", async () => {
    app = mount(App, { target: document.body });
    await settle();
    fake.save.mockRejectedValueOnce("File changed on disk");
    fake.getView.mockResolvedValue({ ...view(), revision: 3 });
    button("Review & save").click();
    await settle();
    primary().click();
    await settle();
    expect(document.querySelector('[aria-label="Review changes before save"]')).not.toBeNull();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain("File changed on disk");
    button("Refresh review").click();
    await settle();
    expect(fake.save).toHaveBeenCalledTimes(1);
    expect(document.querySelector('[role="alert"]')?.textContent).toContain(
      "Review the current diff",
    );
    primary().click();
    await settle();
    expect(fake.save).toHaveBeenCalledTimes(2);
  });
  it("shows a macro draft across panels and projects its byte use", async () => {
    const withMacro = view();
    withMacro.macros = [{ index: 0, actions: [{ kind: "text", keys: [], text: "a", delay: 0 }] }];
    withMacro.macroBytes = 2;
    fake.getView.mockResolvedValue(withMacro);
    fake.macroUsage.mockImplementation(async (actions: { text: string }[]) => ({
      bytes: (actions[0]?.text.length ?? 0) + 1,
      actionBytes: [actions[0]?.text.length || 0],
    }));
    app = mount(App, { target: document.body });
    await settle();
    button("Macros").click();
    await settle();
    const input = document.querySelector<HTMLInputElement>('.action input:not([type="number"])')!;
    input.value = "longer";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    expect(document.querySelector("aside")?.textContent).toContain(
      "7 bytes total projected",
    );
    button("Combos").click();
    await settle();
    expect(button("Macro draft M0")).toBeTruthy();
    button("Macro draft M0").click();
    await settle();
    expect(ui.panel).toBe("macros");
    expect(
      document.querySelector<HTMLInputElement>('.action input:not([type="number"])')?.value,
    ).toBe("longer");
  });
  it("announces keyboard selection and returns focus after closing review", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const keyButton = document.querySelector<SVGGElement>('[data-key-id="r0c0"]')!;
    keyButton.dispatchEvent(new KeyboardEvent("keydown", { key: " ", bubbles: true }));
    await settle();
    expect(keyButton.getAttribute("aria-pressed")).toBe("true");
    const save = button("Review & save");
    save.focus();
    save.click();
    await settle();
    expect(document.activeElement).toBe(primary());
    document.activeElement!.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
    await settle();
    expect(document.querySelector('[aria-label="Review changes before save"]')).toBeNull();
    expect(document.activeElement).toBe(save);
  });
  it("follows the comparison in the count and the legend", async () => {
    const onCommit = { ...view(), diffBase: "git" as const, dirty: false };
    onCommit.diff = [
      {
        section: "layout",
        line: "L0 r0c1: KC_A -> KC_B",
        layer: 0,
        keyId: "r0c1",
        index: null,
        field: null,
        old: "KC_A",
        new: "KC_B",
        oldDescription: "A",
        newDescription: "B",
      },
    ];
    fake.getView.mockResolvedValue(onCommit);
    app = mount(App, { target: document.body });
    await settle();
    expect(document.querySelector(".count-wide")?.textContent).toBe("1 since commit");
    expect(document.querySelector(".pending-button")?.getAttribute("title")).toContain("All of them are saved");
    expect(document.querySelector(".board-caption")?.textContent).toContain("Changed since commit");
    expect(button("Review & save").textContent).toContain("Review & save");
  });
  it("counts changes since the last save by default", async () => {
    app = mount(App, { target: document.body });
    await settle();
    expect(document.querySelector(".count-wide")?.textContent).toBe("No changes");
    expect(document.querySelector(".board-caption")?.textContent).toContain("Changed since save");
  });
  it("opens the changes sheet from the count without focusing save", async () => {
    app = mount(App, { target: document.body });
    await settle();
    document.querySelector<HTMLButtonElement>(".pending-button")!.click();
    await settle();
    expect(document.querySelector('[aria-label="Review changes before save"]')).not.toBeNull();
    expect(document.activeElement?.classList.contains("changes-sheet")).toBe(true);
  });
  it("lists a changed key and jumps to it", async () => {
    const changed = view();
    changed.diff = [
      {
        section: "layout",
        line: "L0 r0c1: KC_A -> KC_B",
        layer: 0,
        keyId: "r0c1",
        index: null,
        field: null,
        old: "KC_A",
        new: "KC_B",
        oldDescription: "A",
        newDescription: "B",
      },
    ];
    const cell = changed.layers[0]![1]!;
    Object.assign(cell, { changed: true, code: 5, label: "B", wire: "KC_B", description: "B" });
    changed.keycodes["layout[0][0][1]"] = { ...key, code: 5, wire: "KC_B", label: "B", description: "B" };
    changed.baseline.keycodes["layout[0][0][1]"] = key;
    changed.names.layers = { 0: "Base" };
    fake.getView.mockResolvedValue(changed);
    app = mount(App, { target: document.body });
    await settle();
    document.querySelector<HTMLButtonElement>(".pending-button")!.click();
    await settle();
    const heading = document.querySelector(".change-group h3")!;
    expect(heading.textContent).toContain("Layer 0 · Base");
    expect(heading.textContent).toContain("1 key");
    const chip = document.querySelector<HTMLButtonElement>(".change-chip")!;
    expect(chip.textContent).toBe("A → B");
    chip.click();
    await settle();
    expect(document.querySelector(".changes-sheet")).toBeNull();
    expect(ui.layer).toBe(0);
    expect(ui.selection).toEqual(["r0c1"]);
  });
  it("shows a swap as one chip and selects both keys from it", async () => {
    const swapped = { ...view(), dirty: true };
    const [first, second] = swapped.layers[0]!;
    swapped.layers[0] = [
      { ...first!, label: "B", wire: "KC_B", code: 5, description: "B" },
      { ...second!, label: "A", wire: "KC_A", code: 4, description: "A" },
    ];
    swapped.story = {
      intents: [{ kind: "keysSwapped", a: { layer: 0, keyId: "r0c0" }, b: { layer: 0, keyId: "r0c1" } }],
      rest: [],
      reference: swapped.baseline,
    };
    fake.getView.mockResolvedValue(swapped);
    app = mount(App, { target: document.body });
    await settle();
    document.querySelector<HTMLButtonElement>(".pending-button")!.click();
    await settle();
    const chips = document.querySelectorAll<HTMLButtonElement>(".change-chip");
    expect(chips.length).toBe(1);
    expect(chips[0]!.textContent).toBe("B ⇄ A");
    expect(document.querySelector(".pending-button .count-wide")?.textContent).toBe("1 change");
    chips[0]!.click();
    await settle();
    expect(ui.layer).toBe(0);
    expect(ui.selection).toEqual(["r0c0", "r0c1"]);
  });
  it("switches the comparison from the sheet", async () => {
    fake.setDiffBase.mockRejectedValueOnce(
      "cannot read the git HEAD version: git failed: fatal: not a git repository",
    );
    app = mount(App, { target: document.body });
    await settle();
    document.querySelector<HTMLButtonElement>(".pending-button")!.click();
    await settle();
    button("Last commit").click();
    await settle();
    expect(fake.setDiffBase).toHaveBeenCalledWith("git");
    expect(ui.message).toContain("layout.vil is not in a Git repository");
    expect(button("Last save").getAttribute("aria-pressed")).toBe("true");
  });
  it("explains an empty sheet and an up-to-date file", async () => {
    const clean = { ...view(), dirty: false };
    fake.getView.mockResolvedValue(clean);
    app = mount(App, { target: document.body });
    await settle();
    document.querySelector<HTMLButtonElement>(".pending-button")!.click();
    await settle();
    expect(document.querySelector(".sheet-empty")?.textContent).toBe("Everything matches the last save.");
    expect(primary().disabled).toBe(true);
    expect(primary().title).toBe("No unsaved changes");
    expect(document.querySelector(".consequence")?.textContent).toBe("layout.vil is up to date.");
  });
  it("marks a layer tab with the yellow dot when the layer has changes", async () => {
    const changed = view();
    changed.diff = [
      {
        section: "layout",
        line: "L0 r0c1: KC_A -> KC_B",
        layer: 0,
        keyId: "r0c1",
        index: null,
        field: null,
        old: "KC_A",
        new: "KC_B",
        oldDescription: "A",
        newDescription: "B",
      },
    ];
    fake.getView.mockResolvedValue(changed);
    app = mount(App, { target: document.body });
    await settle();
    expect(document.querySelectorAll(".canvas-layer-switcher .layers .tab-change")).toHaveLength(1);
  });
  it("leaves layer tabs clean when nothing changed", async () => {
    app = mount(App, { target: document.body });
    await settle();
    expect(document.querySelectorAll(".tab-change")).toHaveLength(0);
  });
  it("renames the layer whose tab menu was opened, and applies it as a rename op", async () => {
    const layered = threeLayers();
    fake.getView.mockResolvedValue(layered);
    app = mount(App, { target: document.body });
    await settle();
    await openLayerMenu(1);
    expect(document.querySelector('[role="menu"] [role="menuitem"]')?.textContent).toContain("Rename…");
    button("Rename…").click();
    await settle();
    const input = nameInput();
    expect(input.value).toBe("Nav");
    expect(document.querySelector("[aria-label='Name item'] h2")?.textContent).toBe("Name layer 1");
    fake.applyOp.mockResolvedValueOnce({ ...threeLayers(1, { 1: "Navigation" }), revision: 2 });
    typeName(input, "Navigation");
    button("Apply").click();
    await settle();
    expect(fake.applyOp).toHaveBeenCalledWith({ type: "rename", kind: "layer", index: 1, name: "Navigation" });
    expect(document.querySelector("[aria-label='Name item']")).toBeNull();
    expect(layerTab(1).textContent).toContain("Navigation");
  });
  it("opens the layer rename dialog from the pencil button beside the layer name", async () => {
    fake.getView.mockResolvedValue(threeLayers());
    app = mount(App, { target: document.body });
    await settle();
    layerTab(1).click();
    await settle();
    const pencil = document.querySelector<HTMLButtonElement>("button[aria-label='Rename layer']");
    expect(pencil).not.toBeNull();
    pencil!.click();
    await settle();
    expect(nameInput().value).toBe("Nav");
    expect(document.querySelector("[aria-label='Name item'] h2")?.textContent).toBe("Name layer 1");
  });

  it("cancels a layer rename with Escape, a scrim click, or Cancel, but not a drag out of the field", async () => {
    fake.getView.mockResolvedValue(threeLayers());
    app = mount(App, { target: document.body });
    await settle();
    await openLayerMenu(2);
    button("Rename…").click();
    await settle();
    document.querySelector<HTMLElement>("[aria-label='Name item']")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await settle();
    expect(document.querySelector("[aria-label='Name item']")).toBeNull();

    await openLayerMenu(2);
    button("Rename…").click();
    await settle();
    const scrim = () => nameInput().closest<HTMLElement>(".overlay")!;
    nameInput().dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    scrim().dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(document.querySelector("[aria-label='Name item']")).not.toBeNull();

    pointer(scrim(), "pointerdown");
    scrim().dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(document.querySelector("[aria-label='Name item']")).toBeNull();

    await openLayerMenu(2);
    button("Rename…").click();
    await settle();
    button("Cancel").click();
    await settle();
    expect(document.querySelector("[aria-label='Name item']")).toBeNull();
    expect(fake.applyOp).not.toHaveBeenCalled();
  });
  it("renames the selected layer from the command palette", async () => {
    fake.getView.mockResolvedValue(threeLayers());
    app = mount(App, { target: document.body });
    await settle();
    layerTab(2).click();
    await settle();
    await runCommand("Layer: rename");
    expect(document.querySelector("[aria-label='Name item'] h2")?.textContent).toBe("Name layer 2");
    typeName(nameInput(), "Symbols");
    button("Apply").click();
    await settle();
    expect(fake.applyOp).toHaveBeenCalledWith({ type: "rename", kind: "layer", index: 2, name: "Symbols" });
  });
});

/** A three-layer view; `names` replaces the saved layer names. */
function threeLayers(revision = 1, names: Record<string, string> = { 1: "Nav" }): ViewModel {
  return { ...view(), revision, layerCount: 3, names: { layers: names, macros: {}, combos: {} } };
}
function layerTab(layer: number): HTMLButtonElement {
  return document.querySelectorAll<HTMLButtonElement>(".canvas-layer-switcher .layers button")[layer]!;
}
async function openLayerMenu(layer: number): Promise<void> {
  layerTab(layer).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  await settle();
}
function nameInput(): HTMLInputElement {
  return document.querySelector<HTMLInputElement>("[aria-label='Name item'] input[aria-label='Name']")!;
}
function typeName(input: HTMLInputElement, value: string): void {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

describe("board edits during a macro draft", () => {
  function shortcut(key: string, init: KeyboardEventInit = {}): void {
    window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, ...init }));
  }
  // Mounts the app with an unapplied macro draft, then returns to the Keymap board.
  async function mountWithMacroDraft(): Promise<void> {
    const withMacro = view();
    withMacro.macros = [{ index: 0, actions: [{ kind: "text", keys: [], text: "a", delay: 0 }] }];
    withMacro.macroBytes = 2;
    fake.getView.mockResolvedValue(withMacro);
    app = mount(App, { target: document.body });
    await settle();
    button("Macros").click();
    await settle();
    const input = document.querySelector<HTMLInputElement>('.action input:not([type="number"])')!;
    input.value = "longer";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    button("Keymap").click();
    await settle();
    expect(ui.drafts.macros).toBe(true);
    ui.selection = ["r0c0"];
  }
  // Identity geometry: client pixels map to board units of 60 px, so r0c0 spans x 0-60 and r0c1 spans x 60-120.
  function boardWithGeometry(): SVGSVGElement {
    const svg = document.querySelector<SVGSVGElement>("svg.keyboard")!;
    Object.assign(svg, {
      getScreenCTM: () => ({ inverse: () => ({}) }),
      setPointerCapture: vi.fn(),
      releasePointerCapture: vi.fn(),
      hasPointerCapture: () => true,
    });
    Object.defineProperty(globalThis, "DOMPoint", {
      configurable: true,
      value: class {
        constructor(
          public x: number,
          public y: number,
        ) {}
        matrixTransform() {
          return this;
        }
      },
    });
    return svg;
  }
  function drop(svg: SVGSVGElement, wire: string): void {
    svg.dispatchEvent(
      new CustomEvent("vile-pointer-drop", {
        bubbles: true,
        detail: { payload: { kind: "keycode", wire, code: 5 }, clientX: 30, clientY: 30 },
      }),
    );
  }
  it("holds Delete, paste, cut, the context menu, layer and swap commands", async () => {
    await mountWithMacroDraft();
    shortcut("Delete");
    shortcut("v", { ctrlKey: true });
    shortcut("x", { ctrlKey: true });
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.message).toBe("Apply or revert the macro draft first");
    expect(ui.selection).toEqual(["r0c0"]);

    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    await settle();
    button("Clear keys").click();
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();

    await runCommand("Layer: clear to KC_NO");
    expect(fake.applyOp).not.toHaveBeenCalled();
    await runCommand("Swap selected keys with");
    expect(ui.swapMark).toBeNull();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.drafts.macros).toBe(true);
  });
  it("holds picker drops and key drags until the draft is applied", async () => {
    await mountWithMacroDraft();
    const svg = boardWithGeometry();
    drop(svg, "KC_B");
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.message).toBe("Apply or revert the macro draft before assigning keys");
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointermove", 90, 30);
    pointer(svg, "pointerup", 90, 30);
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.message).toBe("Apply or revert the macro draft first");
  });
  it("holds the keycode dialog, its submit, and combo trigger clicks", async () => {
    await mountWithMacroDraft();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(ui.mode).toBe("normal");
    expect(ui.message).toBe("Apply or revert the macro draft before assigning keys");

    // A dialog opened before the draft still refuses its submit.
    ui.drafts.macros = false;
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(ui.mode).toBe("insert");
    ui.drafts.macros = true;
    fake.resolveKeycode.mockResolvedValue("KC_B");
    const input = document.querySelector<HTMLInputElement>('[aria-label="Type keycode"] input')!;
    input.value = "KC_B";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(ui.mode).toBe("normal");
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.message).toBe("Apply or revert the macro draft before assigning keys");

    // A swap armed before the draft still refuses its second click.
    ui.swapMark = [{ layer: 0, key: "r0c1" }];
    document.querySelector<SVGGElement>('[data-key-id="r0c0"]')!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.swapMark).toEqual([{ layer: 0, key: "r0c1" }]);

    ui.swapMark = null;
    ui.comboEditing = 0;
    document.querySelector<SVGGElement>('[data-key-id="r0c0"]')!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(ui.message).toBe("Apply or revert the macro draft before assigning keys");
  });
});

describe("definition refresh", () => {
  it("reports a failed refresh in the toast, with the detail on hover", async () => {
    fake.refreshDefinition.mockRejectedValueOnce("HID read timed out");
    app = mount(App, { target: document.body });
    await settle();
    expect(fake.refreshDefinition).toHaveBeenCalledTimes(1);
    expect(ui.message).toBe("Keyboard definition not refreshed");
    expect(ui.messageError).toBe(true);
    const text = document.querySelector<HTMLElement>(".toast span")!;
    expect(text.textContent).toBe("Keyboard definition not refreshed");
    expect(text.title).toBe("HID read timed out");
    expect(document.querySelector(".toast-dismiss")).not.toBeNull();
  });
  it("stays silent when the refresh succeeds", async () => {
    ui.message = "";
    ui.messageError = false;
    fake.refreshDefinition.mockResolvedValueOnce(view());
    app = mount(App, { target: document.body });
    await settle();
    expect(fake.refreshDefinition).toHaveBeenCalledTimes(1);
    expect(ui.message).toBe("");
    expect(ui.messageError).toBe(false);
    expect(document.querySelector(".toast span")!.textContent).toBe("");
  });
});

describe("keyboard reads", () => {
  const corne = (path: string, serial: string): DeviceDto => ({
    path,
    vendorId: 0x4653,
    productId: 0x0004,
    product: "Corne v4",
    serial,
    uid: "9007199254740993",
    vialProtocol: 6,
    error: null,
  });
  const devices: DeviceDto[] = [
    corne("hid:1", "vial:f64c2b3c-1"),
    corne("hid:2", "vial:f64c2b3c-2"),
    {
      ...corne("hid:3", "vial:f64c2b3c-3"),
      product: "Old board",
      uid: null,
      vialProtocol: 5,
      error: "Unsupported Vial protocol 5; expected 6",
    },
  ];
  const keyboard = {
    product: "Corne v4",
    path: "hid:2",
    uid: "9007199254740993",
    readAtMs: 0,
    durationMs: 1250,
    requests: 617,
    definitionDigest: "abc",
  };
  function fromKeyboard(): ViewModel {
    return { ...view(), path: null, dirty: false, diffBase: "device", keyboard, revision: 2 };
  }
  const rows = () => [...document.querySelectorAll(".devices li")];

  it("opens a keyboard without a file after an explicit choice between same-UID units", async () => {
    fake.getView.mockResolvedValue(null);
    fake.listDevices.mockResolvedValue(devices);
    fake.openDevice.mockResolvedValue(fromKeyboard());
    app = mount(App, { target: document.body });
    await settle();
    button("Read a keyboard").click();
    await settle();
    expect(fake.listDevices).toHaveBeenCalledTimes(1);
    expect(rows()).toHaveLength(3);
    // Both units are listed, each marked, and nothing is read before a pick.
    const notes = rows().map((r) => r.querySelector(".device-note")?.textContent ?? "");
    expect(notes[0]).toContain("Another connected keyboard has this UID");
    expect(notes[1]).toContain("Another connected keyboard has this UID");
    expect(notes[2]).toContain("Can't read: Unsupported Vial protocol 5");
    expect(rows()[2]!.querySelector("button")).toBeNull();
    expect(fake.openDevice).not.toHaveBeenCalled();
    rows()[1]!.querySelector<HTMLButtonElement>("button")!.click();
    await settle();
    expect(fake.openDevice).toHaveBeenCalledWith("hid:2", false);
    expect(document.querySelector(".devices")).toBeNull();
    const title = document.querySelector(".document-title")!;
    expect(title.textContent).toContain("Corne v4");
    expect(title.textContent).toContain("Read from keyboard");
    expect(title.getAttribute("title")).toContain("617 read requests");
    expect(title.getAttribute("title")).toContain("Nothing was written to it.");
    expect(document.querySelector(".pending-button")?.textContent).toContain("Matches keyboard");
    expect(document.body.textContent).toContain("Differs from keyboard");
  });

  it("keeps the picker open with the reason when a read fails", async () => {
    fake.getView.mockResolvedValue(null);
    fake.listDevices.mockResolvedValue([devices[0]]);
    fake.openDevice.mockRejectedValue("Reading Corne v4 failed: the keyboard disconnected (request KeymapBuffer)");
    app = mount(App, { target: document.body });
    await settle();
    button("Read a keyboard").click();
    await settle();
    rows()[0]!.querySelector<HTMLButtonElement>("button")!.click();
    await settle();
    expect(document.querySelector(".picker-dialog [role=alert]")?.textContent).toContain(
      "the keyboard disconnected",
    );
    expect(rows()).toHaveLength(1);
    expect(document.querySelector(".document-title")?.textContent).toContain("No layout open");
  });

  it("explains an empty list", async () => {
    fake.getView.mockResolvedValue(null);
    fake.listDevices.mockResolvedValue([]);
    app = mount(App, { target: document.body });
    await settle();
    button("Read a keyboard").click();
    await settle();
    expect(document.querySelector(".picker-dialog")?.textContent).toContain("No Vial keyboard found.");
    button("Cancel").click();
    await settle();
    expect(document.querySelector(".picker-dialog")).toBeNull();
  });

  it("compares the open file with its keyboard and offers it as a comparison", async () => {
    const other = { ...corne("hid:9", "vial:f64c2b3c-9"), uid: "42", product: "Other board" };
    fake.listDevices.mockResolvedValue([other, devices[0]]);
    fake.compareDevice.mockResolvedValue({
      ...view(),
      dirty: false,
      diffBase: "device",
      keyboard: { ...keyboard, path: "hid:1" },
      revision: 2,
    });
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Compare with keyboard…");
    // Only the layout's own keyboard can be compared.
    expect(rows()[0]!.querySelector("button")).toBeNull();
    expect(rows()[0]!.textContent).toContain("Not this layout's keyboard (UID 42)");
    rows()[1]!.querySelector<HTMLButtonElement>("button")!.click();
    await settle();
    expect(fake.compareDevice).toHaveBeenCalledWith("hid:1");
    expect(document.body.textContent).toContain("Differs from keyboard");
    document.querySelector<HTMLButtonElement>(".pending-button")!.click();
    await settle();
    const compare = [...document.querySelectorAll<HTMLButtonElement>(".compare button")];
    expect(compare.map((b) => b.textContent?.trim())).toEqual(["Last save", "Last commit", "Keyboard"]);
    expect(compare[2]!.getAttribute("aria-pressed")).toBe("true");
    expect(document.querySelector(".sheet-empty")?.textContent).toBe(
      "Everything matches Corne v4 as last read.",
    );
  });

  const writeReview = {
    device: { path: "hid:2", product: "Corne v4" },
    summary: "",
    changes: [{ field: "layer 0 r0c1", section: "keymap", from: "KC_B", to: "KC_L", keycode: true, unlock: false }],
    sections: [{ section: "keymap", changes: 1 }],
    noop: false,
    conflicts: 0,
    blocked: null,
    unlock: null,
    digest: "cd".repeat(32),
    counts: { reads: 1200, writes: 0, unlocks: 0 },
  };
  const writeVerdict = {
    fields: [],
    unplanned: [],
    write: ["Write: verified by read-back and by a full read of the keyboard."],
    relocked: false,
    lockError: null,
    synchronized: true,
    journal: "/j",
    counts: { reads: 1800, writes: 1, unlocks: 0 },
  };

  it("writes the layout to the keyboard it was read from, then reads it again", async () => {
    fake.getView.mockResolvedValue(fromKeyboard());
    fake.applyReview.mockResolvedValue(writeReview);
    fake.applyApprove.mockResolvedValue(writeVerdict);
    fake.compareDevice.mockResolvedValue(fromKeyboard());
    fake.listDevices.mockResolvedValue(devices);
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Write to keyboard…");
    expect(fake.listDevices).toHaveBeenCalledOnce();
    expect(fake.applyReview).toHaveBeenCalledWith("hid:2", null);
    button("Write 1 change").click();
    await settle();
    expect(fake.applyApprove).toHaveBeenCalledWith("hid:2", null, "cd".repeat(32));
    button("Done").click();
    await settle();
    expect(fake.compareDevice).toHaveBeenCalledWith("hid:2");
    expect(document.querySelector(".apply-dialog")).toBeNull();
  });

  it("writes to the keyboard at its new path after a replug", async () => {
    fake.getView.mockResolvedValue(fromKeyboard());
    fake.listDevices.mockResolvedValue([corne("hid:7", "vial:f64c2b3c-7")]);
    fake.applyReview.mockReturnValue(new Promise(() => {}));
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Write to keyboard…");
    expect(fake.applyReview).toHaveBeenCalledWith("hid:7", null);
  });

  it("asks which keyboard when its path is gone and two listed keyboards share its UID", async () => {
    fake.getView.mockResolvedValue(fromKeyboard());
    fake.listDevices.mockResolvedValue([devices[0], corne("hid:8", "vial:f64c2b3c-8")]);
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Write to keyboard…");
    expect(fake.applyReview).not.toHaveBeenCalled();
    expect(document.querySelector(".picker-dialog")).not.toBeNull();
  });

  it("reviews again at the keyboard's new path after a replug", async () => {
    fake.getView.mockResolvedValue(fromKeyboard());
    fake.listDevices.mockResolvedValueOnce(devices).mockResolvedValue([corne("hid:7", "vial:f64c2b3c-7")]);
    fake.applyReview
      .mockRejectedValueOnce({ kind: "device", message: "No Vial keyboard at hid:2", counts: null, journal: null })
      .mockReturnValue(new Promise(() => {}));
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Write to keyboard…");
    expect(document.body.textContent).toContain("The keyboard is not available");
    button("Review again").click();
    await settle();
    expect(fake.applyReview).toHaveBeenLastCalledWith("hid:7", null);
  });

  it("does not close the window while a keyboard write runs", async () => {
    fake.getView.mockResolvedValue(fromKeyboard());
    fake.listDevices.mockResolvedValue(devices);
    fake.applyReview.mockResolvedValue(writeReview);
    let finish: (v: unknown) => void = () => {};
    fake.applyApprove.mockReturnValue(new Promise((resolve) => (finish = resolve)));
    fake.compareDevice.mockResolvedValue(fromKeyboard());
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Write to keyboard…");
    button("Write 1 change").click();
    await settle();
    events.handlers.get("request-close")!({ payload: null });
    await settle();
    expect(fake.closeWindow).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain("Wait until the write to the keyboard finishes");
    finish(writeVerdict);
    await settle();
    events.handlers.get("request-close")!({ payload: null });
    await settle();
    expect(fake.closeWindow).toHaveBeenCalledOnce();
  });

  it("opens the journal clean-up sheet from the palette without a layout", async () => {
    fake.listJournals.mockResolvedValue([]);
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Clean up journals…");
    expect(fake.listJournals).toHaveBeenCalledOnce();
    expect(document.querySelector('[aria-label="Journals"]')).not.toBeNull();
    expect(document.body.textContent).toContain("No journals.");
  });

  it("picks the layout's keyboard before writing a file", async () => {
    const other = { ...corne("hid:9", "vial:f64c2b3c-9"), uid: "42", product: "Other board" };
    fake.listDevices.mockResolvedValue([other, devices[0]]);
    fake.applyReview.mockReturnValue(new Promise(() => {}));
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Write to keyboard…");
    expect(document.body.textContent).toContain("Nothing is written until you approve it.");
    expect(rows()[0]!.querySelector("button")).toBeNull();
    rows()[1]!.querySelector<HTMLButtonElement>("button")!.click();
    await settle();
    expect(fake.applyReview).toHaveBeenCalledWith("hid:1", null);
    expect(document.querySelector(".picker-dialog")).toBeNull();
    expect(document.body.textContent).toContain("Reading the keyboard and planning");
  });

  it("asks before replacing unsaved changes with a keyboard read", async () => {
    fake.listDevices.mockResolvedValue([devices[0]]);
    fake.openDevice.mockResolvedValue(fromKeyboard());
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Open from keyboard…");
    expect(document.querySelector(".picker-dialog")).toBeNull();
    expect(document.body.textContent).toContain("Keep the pending changes?");
    button("Discard and open").click();
    await settle();
    rows()[0]!.querySelector<HTMLButtonElement>("button")!.click();
    await settle();
    expect(fake.openDevice).toHaveBeenCalledWith("hid:1", true);
  });
});

describe("keyboard navigation fixes", () => {
  it("swaps with Enter on the target key without opening the keycode dialog", async () => {
    app = mount(App, { target: document.body });
    await settle();
    ui.selection = ["r0c0"];
    ui.cursor = "r0c0";
    await runCommand("Swap selected keys with");
    expect(ui.swapMark).not.toBeNull();
    document
      .querySelector('[data-key-id="r0c1"]')!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(fake.applyOp).toHaveBeenCalledOnce();
    expect(fake.applyOp).toHaveBeenCalledWith({
      type: "swapKeys",
      a: [{ layer: 0, key: "r0c0" }],
      b: [{ layer: 0, key: "r0c1" }],
    });
    expect(document.querySelector('[aria-label="Type keycode"]')).toBeNull();
    expect(ui.mode).toBe("normal");
  });

  it("removes the hidden toast's buttons from the Tab order", async () => {
    vi.useFakeTimers();
    try {
      app = mount(App, { target: document.body });
      await settle();
      const toast = document.querySelector(".toast")!;
      // The refresh failure at mount is a sticky error; dismiss it so the toast starts hidden.
      document.querySelector<HTMLButtonElement>(".toast-dismiss")?.click();
      await tick();
      expect(toast.classList.contains("shown")).toBe(false);
      expect((toast as HTMLElement).inert).toBe(true);
      notify("Updated");
      await tick();
      expect((toast as HTMLElement).inert).toBe(false);
      vi.advanceTimersByTime(3000);
      await tick();
      expect(toast.classList.contains("shown")).toBe(false);
      expect((toast as HTMLElement).inert).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it("ignores board keys while a modal sheet is open", async () => {
    fake.listJournals.mockResolvedValue([]);
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Clean up journals…");
    expect(document.querySelector('[aria-modal="true"]')).not.toBeNull();
    document.body.focus();
    ui.selection = ["r0c0"];
    const layer = ui.layer;
    for (const init of [{ key: "Delete" }, { key: "3" }, { key: "z", ctrlKey: true, metaKey: true }]) {
      window.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, ...init }));
    }
    await settle();
    expect(fake.applyOp).not.toHaveBeenCalled();
    expect(fake.undo).not.toHaveBeenCalled();
    expect(ui.layer).toBe(layer);
    expect(ui.selection).toEqual(["r0c0"]);
  });
});

describe("regions", () => {
  // Region keys dispatch on the focused element and bubble to the window, as real key presses do.
  function press(init: KeyboardEventInit, target: EventTarget = document.activeElement ?? document.body): void {
    target.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
  }
  function keyEl(id: string): SVGElement {
    const found = document.querySelector<SVGElement>(`[data-key-id="${id}"]`);
    if (!found) throw new Error(`Key missing: ${id}`);
    return found;
  }
  async function mountKeymap(): Promise<void> {
    app = mount(App, { target: document.body });
    await settle();
  }

  it("Ctrl+Tab moves from the board key to the inspector", async () => {
    await mountKeymap();
    keyEl("r0c0").focus();
    press({ key: "Tab", ctrlKey: true });
    await settle();
    expect(document.activeElement?.closest("aside")).not.toBeNull();
  });

  it("Ctrl+Shift+Tab moves from the board key to the layer ribbon", async () => {
    await mountKeymap();
    keyEl("r0c0").focus();
    press({ key: "Tab", ctrlKey: true, shiftKey: true });
    await settle();
    expect(document.activeElement?.closest(".canvas-layer-switcher")).not.toBeNull();
  });

  it("returns to the element last focused in a region", async () => {
    await mountKeymap();
    keyEl("r0c1").focus();
    press({ key: "Tab", ctrlKey: true });
    await settle();
    expect(document.activeElement?.closest("aside")).not.toBeNull();
    press({ key: "Tab", ctrlKey: true, shiftKey: true });
    await settle();
    // r0c0 holds the roving tab stop, so landing on r0c1 proves the remembered element was used.
    expect(document.activeElement).toBe(keyEl("r0c1"));
  });

  it("Escape on an inspector control focuses the board's tab stop", async () => {
    await mountKeymap();
    const inspectorButton = document.querySelector<HTMLButtonElement>("aside button")!;
    inspectorButton.focus();
    press({ key: "Escape" }, inspectorButton);
    await settle();
    expect(document.activeElement).toBe(document.querySelector('[data-key-id][tabindex="0"]'));
  });

  it("Ctrl+3 opens Macros and focuses a slot", async () => {
    const withMacros = view();
    withMacros.macros = [
      { index: 0, actions: [{ kind: "text", keys: [], text: "a", delay: 0 }] },
      { index: 1, actions: [] },
    ];
    withMacros.macroBytes = 2;
    fake.getView.mockResolvedValue(withMacros);
    await mountKeymap();
    press({ key: "3", ctrlKey: true }, document.body);
    await settle();
    expect(document.querySelector(".workspace")?.getAttribute("data-workspace")).toBe("macros");
    expect(document.activeElement?.classList.contains("slot-cell")).toBe(true);
  });

  it("Ctrl+Tab does not leave an open rename dialog", async () => {
    await mountKeymap();
    document.querySelector<HTMLButtonElement>("button[aria-label='Rename layer']")!.click();
    await settle();
    const dialog = document.querySelector('[aria-modal="true"]');
    expect(dialog).not.toBeNull();
    press({ key: "Tab", ctrlKey: true });
    await settle();
    expect(dialog!.contains(document.activeElement)).toBe(true);
  });

  it("a digit does not change the layer in a feature workspace", async () => {
    const layered = view();
    layered.layerCount = 3;
    layered.layers = [layered.layers[0]!, layered.layers[0]!, layered.layers[0]!];
    fake.getView.mockResolvedValue(layered);
    await mountKeymap();
    press({ key: "1" }, document.body);
    await settle();
    expect(ui.layer).toBe(1);
    press({ key: "0" }, document.body);
    await settle();
    press({ key: "2", ctrlKey: true }, document.body);
    await settle();
    expect(ui.panel).toBe("combos");
    press({ key: "1" }, document.body);
    await settle();
    expect(ui.layer).toBe(0);
  });

  it("ArrowLeft on a focused toolbar button does not move the board cursor", async () => {
    await mountKeymap();
    ui.cursor = "r0c1";
    button("Commands").focus();
    press({ key: "ArrowLeft" });
    await settle();
    expect(ui.cursor).toBe("r0c1");
    expect(document.activeElement?.closest("header")).not.toBeNull();
  });

  it("an arrow from inside the toolbar group never reaches the board", async () => {
    await mountKeymap();
    ui.cursor = "r0c0";
    // The group's own handler ignores a target that is not one of its buttons, so only the App rule stops this.
    press({ key: "ArrowRight" }, document.querySelector("header.toolbar")!);
    await settle();
    expect(ui.cursor).toBe("r0c0");
  });

  it("Ctrl+R with focus on the board opens the rename dialog", async () => {
    await mountKeymap();
    keyEl("r0c0").focus();
    press({ key: "r", ctrlKey: true });
    await settle();
    expect(document.querySelector('[aria-modal="true"]')).not.toBeNull();
  });

  it("Ctrl+R again closes the rename dialog", async () => {
    await mountKeymap();
    keyEl("r0c0").focus();
    press({ key: "r", ctrlKey: true });
    await settle();
    const dialog = document.querySelector<HTMLElement>('[aria-modal="true"]')!;
    expect(dialog).not.toBeNull();
    press({ key: "r", ctrlKey: true }, document.activeElement as HTMLElement);
    await settle();
    expect(document.querySelector('[aria-modal="true"]')).toBeNull();
  });

  it("ArrowRight on the Keymap tab opens Combos", async () => {
    await mountKeymap();
    button("Keymap").focus();
    press({ key: "ArrowRight" }, button("Keymap"));
    await settle();
    expect(ui.panel).toBe("combos");
    expect(document.querySelector(".workspace")?.getAttribute("data-workspace")).toBe("combos");
  });
});

describe("board and editor keys", () => {
  const press = (target: EventTarget, init: KeyboardEventInit) =>
    target.dispatchEvent(new KeyboardEvent("keydown", { key: "a", bubbles: true, cancelable: true, ...init }));

  it("Ctrl+A on the board key selects every key on the layer", async () => {
    app = mount(App, { target: document.body });
    await settle();
    press(document.querySelector('[data-key-id="r0c0"]')!, { ctrlKey: true });
    await settle();
    expect(ui.selection.length).toBe(ui.view!.board!.keys.length);
    expect(ui.selection).toEqual(["r0c0", "r0c1"]);
  });

  it("Ctrl+A inside an input leaves the selection alone", async () => {
    app = mount(App, { target: document.body });
    await settle();
    ui.selection = ["r0c1"];
    const input = document.createElement("input");
    document.body.append(input);
    press(input, { ctrlKey: true });
    await settle();
    expect(ui.selection).toEqual(["r0c1"]);
    input.remove();
  });

  it("Enter on an active combo trigger field opens the keycode dialog and writes that field", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Combos").click();
    await settle();
    fieldButton("Trigger 1").click();
    await settle();
    fieldButton("Trigger 1").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await settle();
    expect(ui.mode).toBe("insert");
    expect(ui.inspectorPaths).toEqual(["combo[0][0]"]);
    fake.resolveKeycode.mockResolvedValue("KC_B");
    const input = document.querySelector<HTMLInputElement>('[aria-label="Type keycode"] input')!;
    input.value = "KC_B";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(fake.applyOp).toHaveBeenCalledWith({ type: "replaceFields", paths: ["combo[0][0]"], keycode: "KC_B" });
    expect(ui.mode).toBe("normal");
  });

  it("Enter on an inactive combo field does not open the keycode dialog", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Combos").click();
    await settle();
    fieldButton("Trigger 2").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await settle();
    expect(ui.mode).toBe("normal");
  });

  it("Delete on an active combo trigger field writes KC_NO to that path", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Combos").click();
    await settle();
    fieldButton("Trigger 1").click();
    await settle();
    fieldButton("Trigger 1").dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true, cancelable: true }));
    await settle();
    expect(fake.applyOp).toHaveBeenCalledWith({ type: "replaceFields", paths: ["combo[0][0]"], keycode: "KC_NO" });
  });

  it("Choose triggers on board focuses a board key, and Done returns to the combo's slot", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Combos").click();
    await settle();
    button("Choose triggers on board").click();
    await settle();
    expect(document.activeElement).toBe(document.querySelector('.board [data-key-id][tabindex="0"]'));
    button("Done").click();
    await settle();
    expect(ui.comboEditing).toBeNull();
    expect(document.querySelector('.workspace[data-workspace="combos"]')).not.toBeNull();
    expect(document.activeElement).toBe(
      document.querySelector('.slot-cell[data-feature-slot-kind="combo"][data-feature-slot-index="0"]'),
    );
  });

  it("Escape in trigger mode returns to the combo's slot the same way", async () => {
    app = mount(App, { target: document.body });
    await settle();
    button("Combos").click();
    await settle();
    button("Choose triggers on board").click();
    await settle();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await settle();
    expect(ui.comboEditing).toBeNull();
    expect(document.querySelector('.workspace[data-workspace="combos"]')).not.toBeNull();
    expect(document.activeElement).toBe(
      document.querySelector('.slot-cell[data-feature-slot-kind="combo"][data-feature-slot-index="0"]'),
    );
  });

  it("Alt+Enter on a focused board key opens the key menu without starting an edit", async () => {
    app = mount(App, { target: document.body });
    await settle();
    document
      .querySelector('[data-key-id="r0c0"]')!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: true, bubbles: true, cancelable: true }));
    await settle();
    expect(document.querySelector('[role="menu"]')).not.toBeNull();
    expect(ui.mode).toBe("normal");
  });
});

describe("palette view, theme and layer commands", () => {
  afterEach(() => {
    localStorage.removeItem("vile.theme");
    document.documentElement.removeAttribute("data-theme");
  });

  it("switches the board to the matrix from the palette", async () => {
    app = mount(App, { target: document.body });
    await settle();
    expect(button("Matrix").getAttribute("aria-pressed")).toBe("false");
    await runCommand("View: matrix");
    expect(button("Matrix").getAttribute("aria-pressed")).toBe("true");
  });

  it("sets the dark theme from the palette and stores it", async () => {
    localStorage.removeItem("vile.theme");
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Theme: dark");
    expect(localStorage.getItem("vile.theme")).toBe("dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
  });

  it("goes to a layer from the palette with its number", async () => {
    fake.getView.mockResolvedValue(threeLayers());
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Layer: go to");
    const layerInput = document.querySelector<HTMLInputElement>('input[aria-label="layer"]')!;
    expect(layerInput).not.toBeNull();
    typeName(layerInput, "2");
    layerInput.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await settle();
    expect(ui.layer).toBe(2);
  });

  it("Ctrl+F on the board asks for the keycode finder and suppresses the default", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const dispatch = vi.spyOn(window, "dispatchEvent");
    const event = new KeyboardEvent("keydown", { key: "f", ctrlKey: true, bubbles: true, cancelable: true });
    document.querySelector<SVGElement>('[data-key-id="r0c0"]')!.dispatchEvent(event);
    await settle();
    expect(event.defaultPrevented).toBe(true);
    expect(dispatch.mock.calls.some(([e]) => (e as Event).type === "canvas-find-keycode")).toBe(true);
    dispatch.mockRestore();
  });
});

describe("keyboard shortcuts sheet", () => {
  it("opens with Ctrl+/ on the board and closes with Escape, returning focus to the board key", async () => {
    app = mount(App, { target: document.body });
    await settle();
    const boardKey = document.querySelector<HTMLElement>('.board [data-key-id="r0c0"]')!;
    boardKey.focus();
    expect(document.activeElement).toBe(boardKey);
    boardKey.dispatchEvent(new KeyboardEvent("keydown", { key: "/", ctrlKey: true, bubbles: true }));
    await settle();
    expect(document.querySelector(".shortcuts-sheet")).not.toBeNull();
    document.querySelector(".shortcuts-sheet")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await settle();
    expect(document.querySelector(".shortcuts-sheet")).toBeNull();
    expect(document.activeElement).toBe(boardKey);
  });

  it("opens from the palette command Help: keyboard shortcuts", async () => {
    app = mount(App, { target: document.body });
    await settle();
    await runCommand("Help: keyboard shortcuts");
    expect(document.querySelector(".shortcuts-sheet")).not.toBeNull();
  });
});

describe("native menu", () => {
  it("builds no menu outside Tauri, even on macOS", async () => {
    const platform = vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");
    try {
      app = mount(App, { target: document.body });
      await settle();
      expect(menuApi.Menu.new).not.toHaveBeenCalled();
    } finally {
      platform.mockRestore();
    }
  });
});

/** The default view with r0c0 set to macro 0, named Wake, which taps A. */
function macroBoardView(): ViewModel {
  const v = view();
  const macroKey: KeycodeView = {
    code: 0x7700,
    wire: "M0",
    label: "M0",
    description: "Macro Wake",
    tooltip: "Play macro slot 0.",
    category: "Macros",
    parts: { kind: "tap", base: 0x7700, wrapMods: 0, hold: { kind: "none" } },
  };
  v.layers[0]![0] = {
    ...v.layers[0]![0]!,
    wire: "M0",
    label: "M0",
    kind: "macro",
    code: 0x7700,
    description: "Macro 0",
    tooltip: "Play macro slot 0.",
    previous: "M0",
  };
  v.macros = [{ index: 0, actions: [{ kind: "tap", keys: ["KC_A"], text: "", delay: 0 }] }];
  v.names = { layers: {}, macros: { "0": "Wake" }, combos: {} };
  v.keycodes = { ...v.keycodes, "layout[0][0][0]": macroKey, "macro[0][0][1]": key };
  return v;
}
const boardKey = (id: string) =>
  document.querySelector(`.keyboard-viewport svg.keyboard [data-key-id="${id}"]`)!;

describe("macro key hover on the board", () => {
  it("adds the macro's name and actions to the key hover", async () => {
    fake.getView.mockResolvedValue(macroBoardView());
    app = mount(App, { target: document.body });
    await settle();
    expect(boardKey("r0c0").querySelector("title")?.textContent).toBe("Play macro slot 0. · M0\nWake: A");
  });
});

describe("macro key caption on the board", () => {
  it("shows the macro name under the key label", async () => {
    fake.getView.mockResolvedValue(macroBoardView());
    app = mount(App, { target: document.body });
    await settle();
    expect(boardKey("r0c0").querySelector("text.slot-caption")?.textContent).toBe("Wake");
    expect(boardKey("r0c1").querySelector("text.slot-caption")).toBeNull();
  });
});

describe("macro key in the inspector", () => {
  it("shows the macro's actions and opens it in the Macros editor", async () => {
    fake.getView.mockResolvedValue(macroBoardView());
    app = mount(App, { target: document.body });
    await settle();
    ui.selection = ["r0c0"];
    ui.cursor = "r0c0";
    await settle();
    expect(document.querySelector(".inspector .slot-contents")?.textContent).toBe("A");
    document.querySelector<HTMLButtonElement>('.inspector button[aria-label="Edit macro 0"]')!.click();
    await settle();
    expect(ui.panel).toBe("macros");
    expect(document.querySelector('[aria-label="Editing macro M0"]')).not.toBeNull();
  });
});
