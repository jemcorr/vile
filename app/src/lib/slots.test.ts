import { enabledOf, firstUseJump, fitCaption, slotDetail, slotOfCode, usesPhrase, usesOf } from "./slots";
import { describe, expect, it } from "vitest";
import {
  altRepeatSet,
  altRepeatText,
  baselineLabels,
  comboSet,
  comboText,
  currentLabels,
  flat,
  keyOverrideText,
  macroParts,
  macroSet,
  macroText,
  tapDanceText,
  type LabelOf,
} from "./slots";
import type { ViewModel } from "./types";

const labels: Record<string, string> = {
  "combo[0][0]": "A",
  "combo[0][1]": "S",
  "macro[3][0][1]": "Shift",
  "macro[3][1][1]": "A",
  "tap_dance[2][0]": "A",
  "tap_dance[2][2]": "B",
  "key_override[1].trigger": ".",
  "key_override[1].replacement": "Del",
  "alt_repeat_key[4].keycode": ",",
  "alt_repeat_key[4].alt_keycode": ".",
};
const label: LabelOf = (path) => labels[path];

describe("combos", () => {
  const combo = { index: 0, keys: ["KC_A", "KC_S", "KC_NO", "KC_NO"], output: "KC_ESCAPE", outputLabel: "Esc" };

  it("joins trigger labels and the output label", () => {
    expect(comboSet(combo)).toBe(true);
    expect(comboText(combo, label)).toBe("A + S → Esc");
  });

  it("falls back to wire names when a label is missing", () => {
    expect(comboText({ ...combo, index: 7, keys: ["KC_X", "KC_NO", "KC_NO", "KC_NO"], outputLabel: "" }, label)).toBe("KC_X → KC_ESCAPE");
  });

  it("uses placeholders for a missing trigger or output", () => {
    const outputOnly = { index: 0, keys: ["KC_NO", "KC_NO", "KC_NO", "KC_NO"], output: "KC_ESCAPE", outputLabel: "Esc" };
    expect(comboText(outputOnly, label)).toBe("… → Esc");
    const triggersOnly = { ...combo, output: "KC_NO", outputLabel: "" };
    expect(comboText(triggersOnly, label)).toBe("A + S → …");
  });

  it("shows the name when set and nothing for an empty slot", () => {
    expect(comboText(combo, label, "Undo")).toBe("Undo");
    const empty = { index: 5, keys: ["KC_NO", "KC_NO", "KC_NO", "KC_NO"], output: "KC_NO", outputLabel: "" };
    expect(comboSet(empty)).toBe(false);
    expect(comboText(empty, label, "Unused")).toBe("");
  });
});

describe("macros", () => {
  const macro = {
    index: 3,
    actions: [
      { kind: "down" as const, keys: ["KC_LSFT"], text: "", delay: 0 },
      { kind: "tap" as const, keys: ["KC_A", "KC_NO"], text: "", delay: 0 },
      { kind: "text" as const, keys: [], text: "hi", delay: 0 },
      { kind: "delay" as const, keys: [], text: "", delay: 50 },
      { kind: "up" as const, keys: ["KC_LSFT"], text: "", delay: 0 },
    ],
  };

  it("prefixes down and up actions and keeps text and delays", () => {
    expect(macroSet(macro)).toBe(true);
    expect(macroParts({ ...macro, actions: macro.actions.slice(0, 3) }, label)).toEqual(["↓Shift", "A", '"hi"']);
    expect(macroParts({ ...macro, actions: macro.actions.slice(3, 4) }, label)).toEqual(["50 ms"]);
  });

  it("reads the first four actions only", () => {
    expect(macroParts(macro, label)).toEqual(["↓Shift", "A", '"hi"', "50 ms"]);
    expect(macroText(macro, label)).toBe("↓Shift A \"hi\" 50 ms");
  });

  it("reads every action when the limit allows", () => {
    expect(macroParts(macro, label, 5)).toEqual(["↓Shift", "A", '"hi"', "50 ms", "↑KC_LSFT"]);
  });

  it("prefers the macro name and hides an empty macro", () => {
    expect(macroText(macro, label, "Wake")).toBe("Wake");
    const empty = { index: 1, actions: [] };
    expect(macroSet(empty)).toBe(false);
    expect(macroText(empty, label, "Wake")).toBe("");
  });
});

describe("tap dances", () => {
  it("names the set actions and joins them with a middle dot", () => {
    const td = { index: 2, onTap: "KC_A", onHold: "KC_NO", onDoubleTap: "KC_B", onTapHold: "KC_NO", tappingTerm: 200 };
    expect(tapDanceText(td, label)).toBe("Tap A · Double tap B");
  });

  it("drops the action names in the bare form", () => {
    const td = { index: 2, onTap: "KC_A", onHold: "KC_NO", onDoubleTap: "KC_B", onTapHold: "KC_NO", tappingTerm: 200 };
    expect(tapDanceText(td, label, true)).toBe("A · B");
  });
});

describe("key overrides", () => {
  const base = { index: 1, trigger: "KC_DOT", replacement: "KC_DEL", layers: 65535, triggerMods: 1, negativeModMask: 0, suppressedMods: 0, options: 7 };

  it("shows trigger mods, trigger and replacement", () => {
    expect(keyOverrideText(base, label)).toBe("LCTL+. → Del");
  });

  it("uses placeholders and hides an override with no keys", () => {
    expect(keyOverrideText({ ...base, triggerMods: 0, trigger: "KC_NO" }, label)).toBe("… → Del");
    expect(keyOverrideText({ ...base, trigger: "KC_NO", replacement: "KC_NO" }, label)).toBe("");
  });
});

describe("alt repeat keys", () => {
  const entry = { index: 4, keycode: "KC_COMMA", altKeycode: "KC_DOT", allowedMods: 0, options: 0 };

  it("shows key and alternate", () => {
    expect(altRepeatSet(entry)).toBe(true);
    expect(altRepeatText(entry, label)).toBe(", → .");
  });

  it("counts a mask as set and hides an empty entry", () => {
    expect(altRepeatText({ ...entry, altKeycode: "KC_NO" }, label)).toBe(", → …");
    expect(altRepeatSet({ index: 0, keycode: "KC_NO", altKeycode: "KC_NO", allowedMods: 0, options: 1 })).toBe(true);
    expect(altRepeatText({ index: 0, keycode: "KC_NO", altKeycode: "KC_NO", allowedMods: 0, options: 0 }, label)).toBe("");
  });
});

describe("label sources", () => {
  const view = {
    keycodes: { "layout[0][0][1]": { label: "W" } },
    baseline: { keycodes: { "layout[0][0][1]": { label: "B" } } },
  } as unknown as ViewModel;

  it("reads current labels and prefers the baseline label at the comparison point", () => {
    expect(currentLabels(view)("layout[0][0][1]")).toBe("W");
    expect(baselineLabels(view)("layout[0][0][1]")).toBe("B");
    expect(baselineLabels(null)("layout[0][0][1]")).toBeUndefined();
  });

  it("flattens keycap line breaks", () => {
    expect(flat("Esc\nL8")).toBe("Esc L8");
  });
});

describe("slot uses, jumps and switches", () => {
  const key = (layer: number, keyId: string) => ({ feature: "macro" as const, index: 2, path: "", place: { kind: "key" as const, layer, keyId } });
  it("counts uses for one slot and phrases them", () => {
    const view = { slotUses: [key(7, "r4c0"), { ...key(7, "r5c0"), index: 3 }] } as unknown as Parameters<typeof usesOf>[0];
    expect(usesOf(view, "macro", 2)).toHaveLength(1);
    expect(usesPhrase(usesOf(view, "macro", 2))).toBe("1 key");
    expect(usesPhrase([key(7, "r4c0"), key(7, "r5c0")])).toBe("2 keys");
    const slot = { feature: "combo" as const, index: 0, path: "", place: { kind: "slot" as const, feature: "combo" as const, index: 5, field: "output" } };
    expect(usesPhrase([slot, slot, slot])).toBe("3 places");
  });
  it("jumps to the keys on the first use's layer, or to the slot that holds the reference", () => {
    expect(firstUseJump([key(7, "r4c0"), key(7, "r5c0"), key(0, "r6c1")])).toEqual({
      kind: "keys",
      layer: 7,
      keyIds: ["r4c0", "r5c0"],
    });
    const slot = { feature: "tapDance" as const, index: 0, path: "", place: { kind: "slot" as const, feature: "combo" as const, index: 5, field: "output" } };
    expect(firstUseJump([slot])).toEqual({ kind: "slot", panel: "combos", index: 5 });
  });
  it("reads the Enabled switch from the option bits", () => {
    expect(enabledOf("keyOverride", { options: 7 | 0x80 })).toBe(true);
    expect(enabledOf("keyOverride", { options: 7 })).toBe(false);
    expect(enabledOf("altRepeat", { options: 8 })).toBe(true);
    expect(enabledOf("combo", { options: 8 })).toBeUndefined();
  });
});

describe("slot details for board keys", () => {
  const actions = [
    { kind: "down" as const, keys: ["KC_LSFT"], text: "", delay: 0 },
    { kind: "tap" as const, keys: ["KC_A", "KC_NO"], text: "", delay: 0 },
    { kind: "text" as const, keys: [], text: "hi", delay: 0 },
    { kind: "delay" as const, keys: [], text: "", delay: 50 },
    { kind: "up" as const, keys: ["KC_LSFT"], text: "", delay: 0 },
  ];
  const keycodes = Object.fromEntries(Object.entries(labels).map(([path, text]) => [path, { label: text }]));
  const named = {
    macros: [
      { index: 0, actions: [] },
      { index: 3, actions },
    ],
    tapDances: [{ index: 2, onTap: "KC_A", onHold: "KC_NO", onDoubleTap: "KC_B", onTapHold: "KC_NO", tappingTerm: 200 }],
    names: { layers: {}, macros: { "3": "Wake" }, combos: {} },
    keycodes,
  } as unknown as ViewModel;
  const unnamed = { ...named, names: { layers: {}, macros: {}, combos: {} } } as ViewModel;

  it("maps macro and tap dance keycodes to their slots", () => {
    expect(slotOfCode(0x7700)).toEqual({ feature: "macro", index: 0 });
    expect(slotOfCode(0x77ff)).toEqual({ feature: "macro", index: 255 });
    expect(slotOfCode(0x5702)).toEqual({ feature: "tapDance", index: 2 });
    expect(slotOfCode(0x76ff)).toBeNull();
    expect(slotOfCode(0x5800)).toBeNull();
    expect(slotOfCode(4)).toBeNull();
  });

  it("gives a named macro its name, every action, and both on hover", () => {
    expect(slotDetail(named, 0x7703)).toEqual({
      feature: "macro",
      index: 3,
      short: "Wake",
      full: '↓Shift A "hi" 50 ms ↑KC_LSFT',
      hover: 'Wake: ↓Shift A "hi" 50 ms ↑KC_LSFT',
    });
  });

  it("summarizes an unnamed macro from its first actions", () => {
    expect(slotDetail(unnamed, 0x7703)).toEqual({
      feature: "macro",
      index: 3,
      short: '↓Shift A "hi" 50 ms',
      full: '↓Shift A "hi" 50 ms ↑KC_LSFT',
      hover: '↓Shift A "hi" 50 ms ↑KC_LSFT',
    });
  });

  it("gives an empty slot empty texts, even when named", () => {
    const emptyNamed = { ...named, names: { layers: {}, macros: { "0": "Idle" }, combos: {} } } as ViewModel;
    expect(slotDetail(emptyNamed, 0x7700)).toEqual({ feature: "macro", index: 0, short: "", full: "", hover: "" });
  });

  it("gives a tap dance its bare labels and its named actions", () => {
    expect(slotDetail(named, 0x5702)).toEqual({
      feature: "tapDance",
      index: 2,
      short: "A · B",
      full: "Tap A · Double tap B",
      hover: "Tap A · Double tap B",
    });
  });

  it("puts two-line keycap labels on one line", () => {
    const twoLine = { ...named, keycodes: { ...keycodes, "tap_dance[2][0]": { label: "Speed\n0" } } } as unknown as ViewModel;
    expect(slotDetail(twoLine, 0x5702)?.short).toBe("Speed 0 · B");
  });

  it("has no detail for other keycodes, missing slots or no view", () => {
    expect(slotDetail(named, 4)).toBeNull();
    expect(slotDetail(named, 0x7705)).toBeNull();
    expect(slotDetail(named, 0x5700)).toBeNull();
    expect(slotDetail(null, 0x7700)).toBeNull();
  });

  it("cuts a caption to the limit with an ellipsis", () => {
    expect(fitCaption("Wake", 9)).toBe("Wake");
    expect(fitCaption("abcdefghi", 9)).toBe("abcdefghi");
    expect(fitCaption("abcdefghij", 9)).toBe("abcdefgh…");
    expect(fitCaption('↓Shift A "hi" 50 ms', 9)).toBe("↓Shift A…");
    expect(fitCaption("A · Ctrl · B", 9)).toBe("A · Ctrl…");
  });
});
