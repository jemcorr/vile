// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { cycle, entryPoint, isVisible, mainRegion, regionElements, regionOf, type Region } from "./regions";

const KEYMAP = `
  <header class="toolbar"><button>Undo</button></header>
  <nav class="workspace-switcher"><button>Keymap</button><button>Combos</button></nav>
  <main class="board">
    <div class="canvas-layer-switcher">
      <button>L0</button><button aria-current="true">L1</button>
    </div>
    <svg>
      <g data-key-id="r0c0" tabindex="-1"></g>
      <g data-key-id="r0c1" tabindex="0"></g>
    </svg>
  </main>
  <aside>
    <button class="inspector-toggle">Hide</button>
    <div class="canvas-selection-inspector"><button>Apply</button></div>
  </aside>
  <div class="floating-picker-host"><button>Basic</button></div>
  <div class="toast shown"><button class="toast-dismiss">Dismiss</button></div>
`;

const FEATURE = `
  <header class="toolbar"><button>Undo</button></header>
  <nav class="workspace-switcher"><button>Keymap</button></nav>
  <main class="board hidden"><div class="canvas-layer-switcher"><button>L0</button></div></main>
  <aside class="feature-editor">
    <div class="canvas-selection-inspector hidden"><button>Hidden</button></div>
    <div class="canvas-feature-editor">
      <section>
        <div class="feature-slot-list">
          <button class="slot-cell">0</button>
          <button class="slot-cell active">1</button>
        </div>
      </section>
      <div class="slot-form"><input></div>
    </div>
  </aside>
  <div class="floating-picker-host hidden"><button>Basic</button></div>
`;

function mount(html: string): HTMLElement {
  document.body.innerHTML = html;
  return document.body;
}

afterEach(() => {
  document.body.innerHTML = "";
});

function ids(regions: Region[]): string[] {
  return regions.map((region) => region.id);
}

describe("regionElements", () => {
  it("lists the Keymap regions in fixed order", () => {
    const root = mount(KEYMAP);
    expect(ids(regionElements(root, false))).toEqual([
      "toolbar",
      "workspaces",
      "ribbon",
      "board",
      "inspector",
      "picker",
      "toast",
    ]);
  });

  it("lists the feature regions in fixed order and omits ribbon and board", () => {
    const root = mount(FEATURE);
    expect(ids(regionElements(root, true))).toEqual(["toolbar", "workspaces", "slots", "editor"]);
  });

  it("skips hidden regions", () => {
    const root = mount(KEYMAP);
    root.querySelector(".floating-picker-host")!.classList.add("hidden");
    root.querySelector(".toast")!.classList.remove("shown");
    const found = ids(regionElements(root, false));
    expect(found).not.toContain("picker");
    expect(found).not.toContain("toast");
  });

  it("includes the feature inspector only when it is visible", () => {
    const root = mount(FEATURE);
    expect(ids(regionElements(root, true))).not.toContain("inspector");
    root.querySelector(".canvas-selection-inspector")!.classList.remove("hidden");
    expect(ids(regionElements(root, true))).toContain("inspector");
  });

  it("lists a toast only when it is shown and has a button", () => {
    const root = mount(KEYMAP);
    root.querySelector(".toast")!.innerHTML = "<span>Saved</span>";
    expect(ids(regionElements(root, false))).not.toContain("toast");
  });
});

describe("regionOf", () => {
  it("picks the ribbon over the board for a ribbon button", () => {
    const root = mount(KEYMAP);
    const regions = regionElements(root, false);
    const ribbonButton = root.querySelector<HTMLElement>(".canvas-layer-switcher button")!;
    expect(regionOf(ribbonButton, regions)).toBe("ribbon");
  });

  it("returns the board for a board key and null outside every region", () => {
    const root = mount(KEYMAP);
    const regions = regionElements(root, false);
    expect(regionOf(root.querySelector('[data-key-id="r0c0"]'), regions)).toBe("board");
    expect(regionOf(document.body, regions)).toBeNull();
    expect(regionOf(null, regions)).toBeNull();
  });
});

describe("entryPoint", () => {
  it("returns a remembered element that is still connected, visible and enabled", () => {
    const root = mount(KEYMAP);
    const board = root.querySelector<HTMLElement>("main.board")!;
    const key = root.querySelector<SVGElement>('[data-key-id="r0c0"]')!;
    expect(entryPoint("board", board, key)).toBe(key);
  });

  it("falls back when the remembered element is disabled or detached", () => {
    const root = mount('<header class="toolbar"><button id="undo">Undo</button><button id="redo">Redo</button></header>');
    const toolbar = root.querySelector<HTMLElement>("header")!;
    const undo = root.querySelector<HTMLButtonElement>("#undo")!;
    undo.disabled = true;
    expect(entryPoint("toolbar", toolbar, undo)?.id).toBe("redo");
    const gone = document.createElement("button");
    expect(entryPoint("toolbar", toolbar, gone)?.id).toBe("redo");
    undo.disabled = false;
    expect(entryPoint("toolbar", toolbar, undo)).toBe(undo);
  });

  it("board: uses the roving key with tabindex 0", () => {
    const root = mount(KEYMAP);
    const board = root.querySelector<HTMLElement>("main.board")!;
    expect(entryPoint("board", board, undefined)?.getAttribute("data-key-id")).toBe("r0c1");
  });

  it("slots: uses the active slot, else the first slot", () => {
    const root = mount(FEATURE);
    const list = root.querySelector<HTMLElement>(".feature-slot-list")!;
    expect(entryPoint("slots", list, undefined)?.textContent).toBe("1");
    root.querySelector(".slot-cell.active")!.classList.remove("active");
    expect(entryPoint("slots", list, undefined)?.textContent).toBe("0");
  });

  it("ribbon: uses the current layer, else the first button", () => {
    const root = mount(KEYMAP);
    const ribbon = root.querySelector<HTMLElement>(".canvas-layer-switcher")!;
    expect(entryPoint("ribbon", ribbon, undefined)?.textContent).toBe("L1");
    root.querySelector('[aria-current="true"]')!.removeAttribute("aria-current");
    expect(entryPoint("ribbon", ribbon, undefined)?.textContent).toBe("L0");
  });

  it("inspector: a collapsed inspector enters at its toggle", () => {
    const root = mount(KEYMAP);
    const aside = root.querySelector<HTMLElement>("aside")!;
    aside.classList.add("collapsed");
    expect(entryPoint("inspector", aside, undefined)?.classList.contains("inspector-toggle")).toBe(true);
  });

  it("inspector: an expanded inspector enters at its first focusable control", () => {
    const root = mount(KEYMAP);
    const aside = root.querySelector<HTMLElement>("aside")!;
    expect(entryPoint("inspector", aside, undefined)?.textContent).toBe("Hide");
  });

  it("returns null when a region has nothing focusable", () => {
    const root = mount('<div class="floating-picker-host"><span>Nothing here</span></div>');
    const host = root.querySelector<HTMLElement>(".floating-picker-host")!;
    expect(entryPoint("picker", host, undefined)).toBeNull();
  });
});

describe("cycle", () => {
  const regions: Region[] = ["toolbar", "workspaces", "board"].map((id) => ({
    id: id as Region["id"],
    el: document.createElement("div"),
  }));

  it("wraps forward past the last region", () => {
    expect(cycle(regions, "board", 1)?.id).toBe("toolbar");
  });

  it("wraps backward past the first region", () => {
    expect(cycle(regions, "toolbar", -1)?.id).toBe("board");
  });

  it("steps through the middle in either direction", () => {
    expect(cycle(regions, "toolbar", 1)?.id).toBe("workspaces");
    expect(cycle(regions, "board", -1)?.id).toBe("workspaces");
  });

  it("starts at the first region going forward and the last going backward when current is missing", () => {
    expect(cycle(regions, null, 1)?.id).toBe("toolbar");
    expect(cycle(regions, "editor", -1)?.id).toBe("board");
  });

  it("returns null for an empty list", () => {
    expect(cycle([], "toolbar", 1)).toBeNull();
  });
});

describe("isVisible and mainRegion", () => {
  it("treats hidden, hidden-attribute and inert ancestors as not visible", () => {
    const root = mount('<div class="hidden"><span id="a"></span></div><div inert><span id="b"></span></div><span id="c"></span>');
    expect(isVisible(root.querySelector("#a")!)).toBe(false);
    expect(isVisible(root.querySelector("#b")!)).toBe(false);
    expect(isVisible(root.querySelector("#c")!)).toBe(true);
  });

  it("uses slots in feature workspaces and board in Keymap", () => {
    expect(mainRegion(true)).toBe("slots");
    expect(mainRegion(false)).toBe("board");
  });
});
