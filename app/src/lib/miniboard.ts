// What a feature editor's mini board shows: one layer, the keys to highlight
// on it and a one-line note.
import type { SlotUseDto, ViewModel } from "./types";

export interface MiniBoardData {
  layer: number;
  highlight: string[];
  note: string;
}

function keys(count: number): string {
  return `${count} key${count === 1 ? "" : "s"}`;
}

/** Layer 0 keys whose keycode equals one of the combo's triggers. KC_NO is skipped. */
export function comboBoard(view: ViewModel | null, index: number): MiniBoardData {
  const combo = view?.combos.find((c) => c.index === index);
  const empty = !combo || (combo.keys.every((k) => k === "KC_NO") && combo.output === "KC_NO");
  if (empty) return { layer: 0, highlight: [], note: "Empty slot" };
  const codes: number[] = [];
  for (let i = 0; i < 4; i++) {
    const key = view?.keycodes[`combo[${index}][${i}]`];
    if (key && key.wire !== "KC_NO" && key.code !== 0) codes.push(key.code);
  }
  const highlight = (view?.layers[0] ?? [])
    .filter((cell) => codes.includes(cell.code))
    .map((cell) => cell.id);
  const note =
    highlight.length === 0
      ? "No matching key on layer 0"
      : `${highlight.length} matching key${highlight.length === 1 ? "" : "s"} on layer 0`;
  return { layer: 0, highlight, note };
}

/** The layers that hold a key assigned to the slot, in the order of its uses. */
export function useLayers(uses: SlotUseDto[]): number[] {
  const layers: number[] = [];
  for (const use of uses)
    if (use.place.kind === "key" && !layers.includes(use.place.layer)) layers.push(use.place.layer);
  return layers;
}

/** The keys on `layer` that the slot is assigned to. */
export function usesBoard(uses: SlotUseDto[], layer: number): MiniBoardData {
  const highlight = uses.flatMap((use) =>
    use.place.kind === "key" && use.place.layer === layer ? [use.place.keyId] : [],
  );
  return { layer, highlight, note: `${keys(highlight.length)} on layer ${layer}` };
}
