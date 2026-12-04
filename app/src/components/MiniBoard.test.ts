// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { mount, tick, unmount } from "svelte";
import MiniBoard from "./MiniBoard.svelte";
import UsesMiniBoard from "./UsesMiniBoard.svelte";
import { comboBoard } from "../lib/miniboard";
import { ui } from "../lib/state.svelte";
import type { BoardKeyDto, KeyCellDto, SlotUseDto, ViewModel } from "../lib/types";

const ids = ["r0c0", "r0c1", "r0c2", "r1c0"];
const keys: BoardKeyDto[] = ids.map((id, i) => ({
  id,
  row: Number(id[1]),
  col: Number(id[3]),
  x: i,
  y: 0,
  w: 1,
  h: 1,
}));
function layer(wires: string[], codes: number[]): KeyCellDto[] {
  return ids.map((id, i) => ({
    id,
    wire: wires[i]!,
    label: wires[i]!,
    kind: "basic",
    changed: false,
    path: `layout[0][${id}]`,
    code: codes[i]!,
    description: "",
    tooltip: "",
    previous: "",
  }));
}
function key(
  layerIndex: number,
  keyId: string,
  feature: "macro" | "tapDance",
  index: number,
): SlotUseDto {
  return {
    feature,
    index,
    path: `${layerIndex}/${keyId}`,
    place: { kind: "key", layer: layerIndex, keyId },
  };
}
function view(slotUses: SlotUseDto[]): ViewModel {
  return {
    board: { keys },
    layers: [
      layer(["KC_A", "KC_B", "KC_C", "KC_D"], [4, 5, 6, 7]),
      layer(["M0", "KC_TRNS", "KC_TRNS", "KC_TRNS"], [0x7700, 1, 1, 1]),
      layer(["KC_TRNS", "KC_TRNS", "M0", "TD(1)"], [1, 1, 0x7700, 0x5701]),
    ],
    names: { layers: { "2": "Symbols" }, macros: {}, combos: {} },
    combos: [
      { index: 0, keys: ["KC_A", "KC_C", "KC_NO", "KC_NO"], output: "KC_ESC", outputLabel: "Esc" },
    ],
    keycodes: {
      "combo[0][0]": { code: 4, wire: "KC_A" },
      "combo[0][1]": { code: 6, wire: "KC_C" },
      "combo[0][2]": { code: 0, wire: "KC_NO" },
      "combo[0][3]": { code: 0, wire: "KC_NO" },
    },
    slotUses,
  } as unknown as ViewModel;
}

let mounted: ReturnType<typeof mount> | undefined;
afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = undefined;
  document.body.innerHTML = "";
  ui.view = null;
});
function highlighted(): string[] {
  return [...document.querySelectorAll<SVGElement>(".mini-board .key.selected")].map(
    (k) => k.dataset.keyId!,
  );
}
function text(): string {
  return document.body.textContent?.replace(/\s+/g, " ") ?? "";
}

describe("combo mini board", () => {
  it("highlights layer 0 keys that match the triggers, as before", async () => {
    ui.view = view([]);
    mounted = mount(MiniBoard, { target: document.body, props: comboBoard(ui.view, 0) });
    await tick();
    expect(highlighted()).toEqual(["r0c0", "r0c2"]);
    expect(text()).toContain("Layer 0 · Base");
    expect(text()).toContain("2 matching keys on layer 0");
    expect(document.querySelector(".mini-board [aria-label='Layers with this slot']")).toBeNull();
    expect(document.querySelector(".mini-board-keys")!.hasAttribute("inert")).toBe(true);
  });
  it("says so for an empty slot", () => {
    const v = view([]);
    (v.combos[0] as { keys: string[]; output: string }).keys = ["KC_NO", "KC_NO", "KC_NO", "KC_NO"];
    v.combos[0]!.output = "KC_NO";
    expect(comboBoard(v, 0)).toEqual({ layer: 0, highlight: [], note: "Empty slot" });
    expect(comboBoard(v, 9).note).toBe("Empty slot");
  });
});

describe("uses mini board", () => {
  it("shows a slot used only on layer 0 without a switcher", async () => {
    ui.view = view([key(0, "r0c1", "macro", 3)]);
    mounted = mount(UsesMiniBoard, {
      target: document.body,
      props: { feature: "macro", index: 3 },
    });
    await tick();
    expect(highlighted()).toEqual(["r0c1"]);
    expect(text()).toContain("Layer 0 · Base");
    expect(text()).toContain("1 key on layer 0");
    expect(document.querySelectorAll(".mini-board-layers button")).toHaveLength(0);
  });
  it("opens on the first use's layer and switches between the layers that hold one", async () => {
    ui.view = view([
      key(2, "r0c2", "macro", 0),
      key(1, "r0c0", "macro", 0),
      key(2, "r1c0", "tapDance", 1),
    ]);
    mounted = mount(UsesMiniBoard, {
      target: document.body,
      props: { feature: "macro", index: 0 },
    });
    await tick();
    const buttons = [...document.querySelectorAll<HTMLButtonElement>(".mini-board-layers button")];
    expect(buttons.map((b) => b.textContent)).toEqual(["Layer 2", "Layer 1"]);
    expect(buttons[0]!.getAttribute("aria-pressed")).toBe("true");
    expect(highlighted()).toEqual(["r0c2"]);
    expect(text()).toContain("1 key on layer 2");
    // The board draws that layer's keycaps.
    expect(document.querySelector('.mini-board [data-key-id="r0c2"]')?.textContent).toContain("M0");
    buttons[1]!.click();
    await tick();
    expect(highlighted()).toEqual(["r0c0"]);
    expect(text()).toContain("1 key on layer 1");
    expect(buttons[1]!.getAttribute("aria-pressed")).toBe("true");
  });
  it("renders nothing when no key plays the slot", async () => {
    ui.view = view([
      {
        feature: "tapDance",
        index: 1,
        path: "combo",
        place: { kind: "slot", feature: "combo", index: 0, field: "output" },
      },
    ]);
    mounted = mount(UsesMiniBoard, {
      target: document.body,
      props: { feature: "tapDance", index: 1 },
    });
    await tick();
    expect(document.querySelector(".mini-board")).toBeNull();
    await unmount(mounted);
    mounted = mount(UsesMiniBoard, {
      target: document.body,
      props: { feature: "macro", index: 7 },
    });
    await tick();
    expect(document.querySelector(".mini-board")).toBeNull();
  });
});
