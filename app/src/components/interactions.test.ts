// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount, tick } from "svelte";
import KeycodeInput from "./KeycodeInput.svelte";
import Keyboard from "./Keyboard.svelte";
import { startPointerDrag, suppressDragClick } from "../lib/pointer-drag.svelte";
import type { BoardKeyDto, KeyCellDto, KeycodeView, SearchHitDto, ViewModel } from "../lib/types";
import { slotDetail } from "../lib/slots";
const mocks = vi.hoisted(() => ({ search: vi.fn(), resolve: vi.fn() }));
vi.mock("../lib/api", () => ({
  api: { searchKeycodes: mocks.search, resolveKeycode: mocks.resolve },
  errorText: (e: unknown) => String(e),
}));
let mounted: ReturnType<typeof mount> | undefined;
async function settle() {
  for (let i = 0; i < 8; i++) {
    await Promise.resolve();
    await tick();
  }
}
afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = undefined;
  document.body.innerHTML = "";
  vi.clearAllMocks();
});
const hit: SearchHitDto = {
  pickerLabel: "Esc",
  summary: "Escape",
  pickerGroup: "Editing and locks",
  name: "KC_ESCAPE",
  insert: "KC_ESCAPE",
  complete: true,
  label: "Esc",
  group: "basic",
  matched: "KC_ESCAPE",
  code: 41,
  description: "Escape",
  category: "Basic",
};
describe("explicit keycode completion", () => {
  beforeEach(() => {
    mocks.search.mockResolvedValue([hit]);
    mocks.resolve.mockImplementation((text: string) =>
      text === "KC_ESCAPE" ? Promise.resolve("KC_ESCAPE") : Promise.reject("Unknown keycode"),
    );
  });
  it("assigns the highlighted (first) suggestion when typed input is not a keycode", async () => {
    const submit = vi.fn();
    mounted = mount(KeycodeInput, {
      target: document.body,
      props: { initial: "escpe", onsubmit: submit, oncancel: vi.fn() },
    });
    await settle();
    expect(document.querySelector(".hits button.active")?.textContent).toContain("KC_ESCAPE");
    document
      .querySelector("input")!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(submit).toHaveBeenCalledWith("KC_ESCAPE");
  });
  it("assigns the hit the arrows chose, and typed keycodes before an unmoved highlight", async () => {
    const tab: SearchHitDto = { ...hit, name: "KC_TAB", insert: "KC_TAB", matched: "KC_TAB" };
    mocks.search.mockResolvedValue([hit, tab]);
    mocks.resolve.mockImplementation((text: string) =>
      ["KC_ESCAPE", "KC_TAB"].includes(text) ? Promise.resolve(text) : Promise.reject("Unknown keycode"),
    );
    const submit = vi.fn();
    mounted = mount(KeycodeInput, {
      target: document.body,
      props: { initial: "KC_TAB", onsubmit: submit, oncancel: vi.fn() },
    });
    await settle();
    const input = document.querySelector("input")!;
    const key = (k: string) => input.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
    // The typed text is a keycode; the first hit does not replace it.
    key("Enter");
    await settle();
    expect(submit).toHaveBeenLastCalledWith("KC_TAB");
    // Once the arrows move the highlight, Enter takes it.
    key("ArrowDown");
    key("ArrowUp");
    await settle();
    key("Enter");
    await settle();
    expect(submit).toHaveBeenLastCalledWith("KC_ESCAPE");
  });
  it("completes a template hit into the text instead of assigning it", async () => {
    const lt: SearchHitDto = { ...hit, name: "LT", insert: "LT(", matched: "LT" };
    mocks.search.mockResolvedValue([lt]);
    const submit = vi.fn();
    mounted = mount(KeycodeInput, {
      target: document.body,
      props: { initial: "lt", onsubmit: submit, oncancel: vi.fn() },
    });
    await settle();
    const input = document.querySelector("input")!;
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(submit).not.toHaveBeenCalled();
    expect(input.value).toBe("LT(");
  });
  it("assigns a suggestion only after explicit selection", async () => {
    const submit = vi.fn();
    mounted = mount(KeycodeInput, {
      target: document.body,
      props: { initial: "escpe", onsubmit: submit, oncancel: vi.fn() },
    });
    await settle();
    document
      .querySelector(".hits button")!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(document.querySelector<HTMLButtonElement>(".hits button")!.title).toBe(
      `${hit.description}\n${hit.name}`,
    );
    expect(document.activeElement).toBe(document.querySelector("input"));
    document
      .querySelector("input")!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle();
    expect(submit).toHaveBeenCalledWith("KC_ESCAPE");
  });
});
const keys: BoardKeyDto[] = [
  { id: "a", row: 0, col: 0, x: 0, y: 0, w: 1, h: 1 },
  { id: "b", row: 0, col: 1, x: 2, y: 0, w: 1, h: 1 },
];
const cells: KeyCellDto[] = keys.map((key) => ({
  id: key.id,
  code: 4,
  wire: "KC_A",
  label: "A",
  kind: "basic",
  changed: false,
  path: `layout[0][0][${key.col}]`,
  description: "A",
  tooltip: "Detailed behavior while this key is held.",
  previous: "KC_A",
}));
function pointer(
  svg: EventTarget,
  type: string,
  x: number,
  y: number,
  alt = false,
  id = 1,
  modifiers: { shiftKey?: boolean; ctrlKey?: boolean } = {},
) {
  const event = new MouseEvent(type, {
    bubbles: true,
    clientX: x,
    clientY: y,
    button: 0,
    altKey: alt,
    shiftKey: modifiers.shiftKey ?? false,
    ctrlKey: modifiers.ctrlKey ?? false,
  });
  Object.defineProperty(event, "pointerId", { value: id });
  svg.dispatchEvent(event);
}
async function board(boardKeys = keys) {
  const drag = vi.fn(),
    marquee = vi.fn(),
    click = vi.fn(),
    blank = vi.fn(),
    assign = vi.fn(),
    edit = vi.fn();
  mounted = mount(Keyboard, {
    target: document.body,
    props: {
      keys: boardKeys,
      cells,
      cursor: "a",
      selection: [],
      onkeyclick: click,
      onmarquee: marquee,
      onblankclick: blank,
      ondragkey: drag,
      onassign: assign,
      onedit: edit,
      onmenu: vi.fn(),
    },
  });
  await settle();
  const svg = document.querySelector("svg")!;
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
  return { svg, drag, marquee, click, blank, assign, edit };
}
describe("board pointer controller", () => {
  it("marks a changed key and shows its value at the comparison point on hover", async () => {
    const before: KeycodeView = {
      code: 4,
      wire: "KC_A",
      label: "A",
      description: "A",
      tooltip: "Detailed behavior while this key is held.",
      category: "Basic",
      parts: { kind: "tap", base: 4, wrapMods: 0, hold: { kind: "none" } },
    };
    const changed = cells.map((cell) =>
      cell.id === "a" ? { ...cell, changed: true, code: 5, wire: "KC_B", label: "B", description: "B", previous: "KC_A" } : cell,
    );
    mounted = mount(Keyboard, {
      target: document.body,
      props: {
        keys,
        cells: changed,
        baseline: { "layout[0][0][0]": before },
        cursor: "a",
        selection: [],
        onkeyclick: vi.fn(),
        onmarquee: vi.fn(),
        onblankclick: vi.fn(),
        ondragkey: vi.fn(),
        onassign: vi.fn(),
        onedit: vi.fn(),
        onmenu: vi.fn(),
      },
    });
    await settle();
    const key = document.querySelector('[data-key-id="a"]')!;
    expect(key.querySelector("title")?.textContent).toContain("\nWas A");
    expect(key.getAttribute("aria-label")).toBe("a: B, changed");
    expect(key.querySelector("circle")).not.toBeNull();
  });
  it("uses detailed behavior in the board hover while keeping the drawn label compact", async () => {
    await board();
    const key = document.querySelector('[data-key-id="a"]')!;
    expect(key.querySelector("title")?.textContent).toBe(`${cells[0]!.tooltip} · KC_A`);
    expect(key.querySelector("text")?.textContent).toBe("A");
    expect(key.querySelector("text")?.textContent).not.toContain(cells[0]!.tooltip);
  });
  it("selects a captured pointer click once even when the browser retargets click to the SVG", async () => {
    const { svg, click } = await board();
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointerup", 30, 30);
    svg.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(click).toHaveBeenCalledExactlyOnceWith("a", false);
  });
  it("passes Shift as the toggle modifier on key clicks", async () => {
    const { svg, click } = await board();
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointerup", 30, 30);
    expect(click).toHaveBeenLastCalledWith("a", false);
    pointer(svg, "pointerdown", 30, 30, false, 1, { shiftKey: true });
    pointer(svg, "pointerup", 30, 30, false, 1, { shiftKey: true });
    expect(click).toHaveBeenLastCalledWith("a", true);
  });
  it("marks only selected keys, and keeps the cursor class without a selection", async () => {
    const props = (selection: string[]) => ({
      keys,
      cells,
      cursor: "a",
      selection,
      onkeyclick: vi.fn(),
      onmarquee: vi.fn(),
      onblankclick: vi.fn(),
      ondragkey: vi.fn(),
      onassign: vi.fn(),
      onedit: vi.fn(),
      onmenu: vi.fn(),
    });
    mounted = mount(Keyboard, { target: document.body, props: props(["a"]) });
    await settle();
    expect(document.querySelector('[data-key-id="a"]')!.classList).toContain("selected");
    await unmount(mounted);
    mounted = mount(Keyboard, { target: document.body, props: props([]) });
    await settle();
    const key = document.querySelector('[data-key-id="a"]')!;
    expect(key.classList).not.toContain("selected");
    expect(key.classList).toContain("cursor");
  });
  it("reports a completed empty click once but ignores marquee and canceled gestures", async () => {
    const { svg, blank, marquee } = await board();
    pointer(svg, "pointerdown", 70, -10);
    pointer(svg, "pointerup", 70, -10);
    svg.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(blank).toHaveBeenCalledTimes(1);
    pointer(svg, "pointerdown", 70, -10);
    pointer(svg, "pointermove", 190, 70);
    pointer(svg, "pointerup", 190, 70);
    svg.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(blank).toHaveBeenCalledTimes(1);
    expect(marquee).toHaveBeenCalledWith(["b"], false, "b");
    pointer(svg, "pointerdown", 70, -10);
    pointer(svg, "pointercancel", 70, -10);
    pointer(svg, "pointerup", 70, -10);
    expect(blank).toHaveBeenCalledTimes(1);
  });
  it("moves focus off a toolbar button when the board is pressed", async () => {
    const { svg } = await board();
    const toolbar = document.createElement("button");
    document.body.append(toolbar);
    toolbar.focus();
    expect(document.activeElement).toBe(toolbar);
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointerup", 30, 30);
    expect(document.activeElement).not.toBe(toolbar);
    toolbar.remove();
  });
  it("starts a marquee from a gap between keys", async () => {
    const { svg, click, blank, marquee } = await board();
    pointer(svg, "pointerdown", 92, 20);
    pointer(svg, "pointermove", 160, 70);
    pointer(svg, "pointerup", 160, 70);
    expect(marquee).toHaveBeenCalledWith(["b"], false, "b");
    expect(click).not.toHaveBeenCalled();
    expect(blank).not.toHaveBeenCalled();
  });
  it("treats the curve of a keycap corner as blank and the body as the key", async () => {
    const { svg, click, blank } = await board();
    pointer(svg, "pointerdown", 59, 59);
    pointer(svg, "pointerup", 59, 59);
    expect(blank).toHaveBeenCalledTimes(1);
    expect(click).not.toHaveBeenCalled();
    pointer(svg, "pointerdown", 50, 50);
    pointer(svg, "pointerup", 50, 50);
    expect(click).toHaveBeenCalledExactlyOnceWith("a", false);
  });
  it("treats an unpainted key gutter as blank, including rotated secondary keys", async () => {
    const { svg, click, blank } = await board([
      { ...keys[0]!, r: 90, rx: 0, ry: 0, secondary: { x: 1, y: 0, w: 1, h: 1 } },
    ]);
    pointer(svg, "pointerdown", -30, 61);
    pointer(svg, "pointerup", -30, 61);
    expect(blank).toHaveBeenCalledTimes(1);
    expect(click).not.toHaveBeenCalled();
    pointer(svg, "pointerdown", -30, 90);
    pointer(svg, "pointerup", -30, 90);
    expect(click).toHaveBeenCalledExactlyOnceWith("a", false);
  });
  it("ignores other pointers and checks the release position even without a move event", async () => {
    const { svg, click, blank, drag, marquee } = await board();
    pointer(svg, "pointerdown", 70, -10);
    pointer(svg, "pointerup", 70, -10, false, 2);
    expect(blank).not.toHaveBeenCalled();
    pointer(svg, "pointerup", 190, 70);
    expect(blank).not.toHaveBeenCalled();
    expect(marquee).toHaveBeenCalledWith(["b"], false, "b");
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointermove", 150, 30, false, 2);
    pointer(svg, "pointercancel", 30, 30, false, 2);
    pointer(svg, "pointerup", 150, 30);
    expect(drag).toHaveBeenCalledWith("a", "b", false);
    expect(click).not.toHaveBeenCalled();
  });
  it("opens inline editing when a captured double-click targets the SVG", async () => {
    const { svg, edit } = await board();
    svg.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, clientX: 30, clientY: 30 }));
    expect(edit).toHaveBeenCalledExactlyOnceWith("a");
  });
  it("swaps a dragged key and suppresses its trailing click", async () => {
    const { svg, drag, click } = await board();
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointermove", 150, 30);
    pointer(svg, "pointerup", 150, 30);
    document
      .querySelector('[data-key-id="b"]')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(drag).toHaveBeenCalledWith("a", "b", false);
    expect(click).not.toHaveBeenCalled();
  });
  it("uses Alt at drop for copy", async () => {
    const { svg, drag } = await board();
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointermove", 150, 30);
    pointer(svg, "pointerup", 150, 30, true);
    expect(drag).toHaveBeenCalledWith("a", "b", true);
  });
  it("cancels a drag on Escape without an edit", async () => {
    const { svg, drag, marquee } = await board();
    pointer(svg, "pointerdown", 30, 30);
    pointer(svg, "pointermove", 150, 30);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    pointer(svg, "pointerup", 150, 30);
    expect(drag).not.toHaveBeenCalled();
    expect(marquee).not.toHaveBeenCalled();
  });
  it("starts marquee selection only in empty board space", async () => {
    const { svg, drag, marquee } = await board();
    pointer(svg, "pointerdown", 70, -10);
    pointer(svg, "pointermove", 190, 70);
    pointer(svg, "pointerup", 190, 70);
    expect(marquee).toHaveBeenCalledWith(["b"], false, "b");
    expect(drag).not.toHaveBeenCalled();
  });
});

describe("picker pointer dragging", () => {
  async function source() {
    const state = await board();
    const tile = document.createElement("button");
    Object.assign(tile, {
      setPointerCapture: vi.fn(),
      releasePointerCapture: vi.fn(),
      hasPointerCapture: () => true,
    });
    tile.addEventListener("pointerdown", (event) =>
      startPointerDrag(event, { kind: "keycode", wire: "KC_B", code: 5 }, "B"),
    );
    document.body.append(tile);
    if (!document.elementFromPoint) document.elementFromPoint = () => null;
    vi.spyOn(document, "elementFromPoint").mockReturnValue(
      document.querySelector('[data-key-id="b"]'),
    );
    return { ...state, tile };
  }
  afterEach(() => vi.restoreAllMocks());
  it("assigns only the key under the drop and suppresses the source click", async () => {
    const { tile, assign, click } = await source();
    pointer(tile, "pointerdown", 10, 100);
    pointer(window, "pointermove", 150, 30);
    pointer(window, "pointerup", 150, 30);
    expect(assign).toHaveBeenCalledExactlyOnceWith("b", "KC_B");
    expect(click).not.toHaveBeenCalled();
    expect(suppressDragClick()).toBe(true);
  });
  it("cancels picker dragging on Escape without assignment", async () => {
    const { tile, assign } = await source();
    pointer(tile, "pointerdown", 10, 100);
    pointer(window, "pointermove", 150, 30);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    pointer(window, "pointerup", 150, 30);
    expect(assign).not.toHaveBeenCalled();
  });
});

describe("macro and tap dance keys on the board", () => {
  const slotKeys: BoardKeyDto[] = ["a", "b", "c", "d"].map((id, col) => ({ id, row: 0, col, x: col, y: 0, w: 1, h: 1 }));
  // M0 (unnamed, five actions), M2 (named Wake), M1 (empty), TD1.
  const slotCodes = [0x7700, 0x7702, 0x7701, 0x5701];
  const slotCells: KeyCellDto[] = slotKeys.map((key, i) => {
    const code = slotCodes[i]!;
    const macro = code >= 0x7700;
    const wire = macro ? `M${code - 0x7700}` : `TD(${code - 0x5700})`;
    return {
      id: key.id,
      code,
      wire,
      label: macro ? `M${code - 0x7700}` : `TD${code - 0x5700}`,
      kind: macro ? "macro" : "tapDance",
      changed: false,
      path: `layout[0][0][${key.col}]`,
      description: wire,
      tooltip: "Plays a slot.",
      previous: wire,
    };
  });
  const slotView = {
    macros: [
      {
        index: 0,
        actions: [
          { kind: "down", keys: ["KC_LSFT"], text: "", delay: 0 },
          { kind: "tap", keys: ["KC_A"], text: "", delay: 0 },
          { kind: "text", keys: [], text: "hello", delay: 0 },
          { kind: "delay", keys: [], text: "", delay: 50 },
          { kind: "up", keys: ["KC_LSFT"], text: "", delay: 0 },
        ],
      },
      { index: 1, actions: [] },
      { index: 2, actions: [{ kind: "tap", keys: ["KC_A"], text: "", delay: 0 }] },
    ],
    tapDances: [{ index: 1, onTap: "KC_A", onHold: "KC_LCTL", onDoubleTap: "KC_NO", onTapHold: "KC_NO", tappingTerm: 200 }],
    names: { layers: {}, macros: { "2": "Wake" }, combos: {} },
    keycodes: {
      "macro[0][0][1]": { label: "Shift" },
      "macro[0][1][1]": { label: "A" },
      "macro[0][4][1]": { label: "Shift" },
      "macro[2][0][1]": { label: "A" },
      "tap_dance[1][0]": { label: "A" },
      "tap_dance[1][1]": { label: "Ctrl" },
    },
  } as unknown as ViewModel;
  async function slotBoard(withDetails = true) {
    mounted = mount(Keyboard, {
      target: document.body,
      props: {
        keys: slotKeys,
        cells: slotCells,
        cursor: "a",
        selection: [],
        onkeyclick: vi.fn(),
        onmarquee: vi.fn(),
        onblankclick: vi.fn(),
        ondragkey: vi.fn(),
        onassign: vi.fn(),
        onedit: vi.fn(),
        onmenu: vi.fn(),
        ...(withDetails ? { detailOf: (code: number) => slotDetail(slotView, code) } : {}),
      },
    });
    await settle();
  }
  const title = (id: string) => document.querySelector(`[data-key-id="${id}"] title`)?.textContent;

  it("adds every action to the hover of a macro or tap dance key", async () => {
    await slotBoard();
    expect(title("a")).toBe('Plays a slot. · M0\n↓Shift A "hello" 50 ms ↑Shift');
    expect(title("b")).toBe("Plays a slot. · M2\nWake: A");
    expect(title("c")).toBe("Plays a slot. · M1");
    expect(title("d")).toBe("Plays a slot. · TD(1)\nTap A · Hold Ctrl");
  });

  it("adds nothing to the hover without slot details, as on mini boards", async () => {
    await slotBoard(false);
    expect(title("a")).toBe("Plays a slot. · M0");
  });

  it("captions a key with the macro name or a cut summary, under the unchanged label", async () => {
    await slotBoard();
    const caption = (id: string) =>
      document.querySelector(`[data-key-id="${id}"] text.slot-caption`)?.textContent ?? null;
    expect(caption("a")).toBe("↓Shift A…");
    expect(caption("b")).toBe("Wake");
    expect(caption("c")).toBeNull();
    expect(caption("d")).toBe("A · Ctrl");
    expect(document.querySelector('[data-key-id="a"] text')?.textContent).toBe("M0");
  });

  it("draws no caption without slot details", async () => {
    await slotBoard(false);
    expect(document.querySelector("text.slot-caption")).toBeNull();
  });
});
