// Feature slot summaries for the slot grids, the changes sheet and the Revert labels.
import type { AltRepeatDto, ComboDto, KeyOverrideDto, MacroActionDto, MacroDto, SlotKind, SlotUseDto, TapDanceDto, ViewModel } from "./types";
import type { ChangeJump } from "./changes";
import { ALT_REPEAT_OPTION_BITS, KEY_OVERRIDE_OPTION_BITS, MOD_BITS, hasBit } from "./bits";
import type { Panel } from "./modes";

/** The keycap label at a keycode path ("combo[0][1]"), or undefined when there is none. */
export type LabelOf = (path: string) => string | undefined;

export function currentLabels(view: ViewModel | null): LabelOf {
  return (path) => view?.keycodes[path]?.label;
}

/** Labels at the comparison point: the baseline value where it differs, else the current one. */
export function baselineLabels(view: ViewModel | null): LabelOf {
  return (path) => view?.baseline?.keycodes[path]?.label ?? view?.keycodes[path]?.label;
}

/** Keycap labels hold "\n" between lines. Text and tooltips outside a keycap use one line. */
export const flat = (text: string): string => text.split("\n").join(" ");

export function comboSet(combo: ComboDto): boolean {
  return combo.keys.some((key) => key !== "KC_NO") || combo.output !== "KC_NO";
}

/** "triggers → output", or the combo name when it has one. Empty for an empty slot. */
export function comboText(combo: ComboDto, label: LabelOf, name?: string): string {
  if (!comboSet(combo)) return "";
  if (name) return name;
  const triggers = combo.keys
    .map((key, i) => (key === "KC_NO" ? "" : label(`combo[${combo.index}][${i}]`) || key))
    .filter(Boolean)
    .join(" + ");
  const output = combo.output === "KC_NO" ? "" : combo.outputLabel || combo.output;
  return (triggers || "…") + " → " + (output || "…");
}

export function macroSet(macro: MacroDto): boolean {
  return macro.actions.length > 0;
}

/** The first four actions joined with spaces, or the macro name when it has one. */
export function macroText(macro: MacroDto, label: LabelOf, name?: string): string {
  if (!macroSet(macro)) return "";
  if (name) return name;
  return macroParts(macro, label).join(" ");
}

/** Display parts of the first `limit` actions. The slot grid shows the first four. */
export function macroParts(macro: MacroDto, label: LabelOf, limit = 4): string[] {
  if (!macroSet(macro)) return [];
  return macro.actions.slice(0, limit).flatMap((action, i) => macroPart(macro.index, action, i, label));
}

function macroPart(index: number, action: MacroActionDto, i: number, label: LabelOf): string[] {
  if (action.kind === "text") return ['"' + action.text + '"'];
  if (action.kind === "delay") return [action.delay + " ms"];
  const prefix = action.kind === "down" ? "↓" : action.kind === "up" ? "↑" : "";
  return action.keys
    .map((key, k) => (key === "KC_NO" ? "" : label(`macro[${index}][${i}][${k + 1}]`) || key))
    .filter(Boolean)
    .map((text) => prefix + text);
}

export function tapDanceSet(td: TapDanceDto): boolean {
  return [td.onTap, td.onHold, td.onDoubleTap, td.onTapHold].some((key) => key !== "KC_NO");
}

/** "Tap x · Hold y" for the four actions that are set. `bare` drops the action names: "x · y". */
export function tapDanceText(td: TapDanceDto, label: LabelOf, bare = false): string {
  const keys = [td.onTap, td.onHold, td.onDoubleTap, td.onTapHold];
  const names = ["Tap", "Hold", "Double tap", "Tap and hold"];
  return keys
    .map((key, i) =>
      key === "KC_NO" ? "" : (bare ? "" : names[i] + " ") + (label(`tap_dance[${td.index}][${i}]`) || key),
    )
    .filter(Boolean)
    .join(" · ");
}

/** The slot a macro (0x7700 + n) or tap dance (0x5700 + n) keycode plays, else null. */
export function slotOfCode(code: number): { feature: "macro" | "tapDance"; index: number } | null {
  if (code >= 0x7700 && code <= 0x77ff) return { feature: "macro", index: code - 0x7700 };
  if (code >= 0x5700 && code <= 0x57ff) return { feature: "tapDance", index: code - 0x5700 };
  return null;
}

/** What a macro or tap dance key plays. All three texts are "" for an empty slot. */
export interface SlotDetail {
  feature: "macro" | "tapDance";
  index: number;
  /** The macro name, else a compact summary, on one line and uncut. */
  short: string;
  /** Every action, on one line. */
  full: string;
  /** The board hover line: "name: full" for a named macro, else `full`. */
  hover: string;
}

/** The detail of the slot `code` plays, or null for other keycodes and for slots the document lacks. */
export function slotDetail(view: ViewModel | null, code: number): SlotDetail | null {
  const slot = slotOfCode(code);
  if (!slot || !view) return null;
  const label = currentLabels(view);
  if (slot.feature === "macro") {
    const macro = view.macros.find((candidate) => candidate.index === slot.index);
    if (!macro) return null;
    const name = view.names.macros[slot.index];
    const full = flat(macroParts(macro, label, macro.actions.length).join(" "));
    return {
      ...slot,
      short: flat(macroText(macro, label, name)),
      full,
      hover: name && full ? `${name}: ${full}` : full,
    };
  }
  const td = view.tapDances.find((candidate) => candidate.index === slot.index);
  if (!td) return null;
  const full = flat(tapDanceText(td, label));
  return { ...slot, short: flat(tapDanceText(td, label, true)), full, hover: full };
}

/** `text` cut to at most `max` characters (code points), ending in "…" when cut. */
export function fitCaption(text: string, max: number): string {
  const chars = [...text];
  if (chars.length <= max) return text;
  return chars.slice(0, Math.max(0, max - 1)).join("").trimEnd() + "…";
}

export function keyOverrideSet(ko: KeyOverrideDto): boolean {
  return ko.trigger !== "KC_NO" || ko.replacement !== "KC_NO";
}

/** "Mods+trigger → replacement". Trigger modifiers use their wire names. */
export function keyOverrideText(ko: KeyOverrideDto, label: LabelOf): string {
  if (!keyOverrideSet(ko)) return "";
  const mods = MOD_BITS.filter((bit) => hasBit(ko.triggerMods, bit.bit))
    .map((bit) => bit.name)
    .join("+");
  const trigger = ko.trigger === "KC_NO" ? "" : label(`key_override[${ko.index}].trigger`) || ko.trigger;
  const replacement = ko.replacement === "KC_NO" ? "" : label(`key_override[${ko.index}].replacement`) || ko.replacement;
  const left = [mods, trigger].filter(Boolean).join("+");
  return (left || "…") + " → " + (replacement || "…");
}

export function altRepeatSet(ar: AltRepeatDto): boolean {
  return ar.keycode !== "KC_NO" || ar.altKeycode !== "KC_NO" || ar.allowedMods !== 0 || ar.options !== 0;
}

/** "key → alternate". */
export function altRepeatText(ar: AltRepeatDto, label: LabelOf): string {
  if (!altRepeatSet(ar)) return "";
  const key = ar.keycode === "KC_NO" ? "" : label(`alt_repeat_key[${ar.index}].keycode`) || ar.keycode;
  const alt = ar.altKeycode === "KC_NO" ? "" : label(`alt_repeat_key[${ar.index}].alt_keycode`) || ar.altKeycode;
  return (key || "…") + " → " + (alt || "…");
}

/** The panel that edits each family, for jumps. */
export const PANEL_OF: Record<SlotKind, Panel> = {
  combo: "combos",
  macro: "macros",
  tapDance: "tapDances",
  keyOverride: "keyOverrides",
  altRepeat: "altRepeat",
};

/** Every keycode that plays slot `index` of `feature`, from the view. */
export function usesOf(view: ViewModel | null, feature: SlotKind, index: number): SlotUseDto[] {
  return (view?.slotUses ?? []).filter((use) => use.feature === feature && use.index === index);
}

/** "1 key", "2 keys" when every place is a key or knob, else "3 places". */
export function usesPhrase(uses: SlotUseDto[]): string {
  if (uses.every((use) => use.place.kind !== "slot")) {
    return uses.length === 1 ? "1 key" : `${uses.length} keys`;
  }
  return uses.length === 1 ? "1 place" : `${uses.length} places`;
}

/** The jump to the first of `uses`: the keys on that layer, the layer of a knob, or the slot. */
export function firstUseJump(uses: SlotUseDto[]): ChangeJump {
  const first = uses[0]!;
  if (first.place.kind === "key") {
    const layer = first.place.layer;
    return {
      kind: "keys",
      layer,
      keyIds: uses.flatMap((use) =>
        use.place.kind === "key" && use.place.layer === layer ? [use.place.keyId] : [],
      ),
    };
  }
  if (first.place.kind === "knob") return { kind: "layer", layer: first.place.layer };
  return { kind: "slot", panel: PANEL_OF[first.place.feature], index: first.place.index };
}

/** The Enabled switch of a key override or alt repeat key, from its option bits. */
export function enabledOf(kind: SlotKind, dto: { options: number }): boolean | undefined {
  const table =
    kind === "keyOverride" ? KEY_OVERRIDE_OPTION_BITS : kind === "altRepeat" ? ALT_REPEAT_OPTION_BITS : null;
  if (!table) return undefined;
  const bit = table.find((entry) => entry.name === "enabled")?.bit;
  return bit === undefined ? undefined : ((dto.options >> bit) & 1) === 1;
}
