<script lang="ts">
  // Read-only board for feature editors: one layer, with some keys highlighted. It renders
  // the production Keyboard component, so geometry and keycap labels match the main board.
  // The keys are inert, which removes pointer and keyboard interaction. With more than one
  // layer to offer, the head shows a layer switcher.
  import Keyboard from "./Keyboard.svelte";
  import { ui } from "../lib/state.svelte";
  import { rotate } from "../lib/interactions";
  import type { BoardKeyDto } from "../lib/types";

  interface Props {
    layer: number;
    highlight: string[];
    note: string;
    /** Layers to switch between; the switcher shows only with two or more. */
    layers?: number[];
    onlayer?: (layer: number) => void;
  }
  let { layer, highlight, note, layers = [], onlayer }: Props = $props();

  const view = $derived(ui.view);
  const rawKeys = $derived(view?.board?.keys ?? []);
  // The shared board bounds clamp the viewBox origin at 0, so the drawn keys sit off-centre
  // when a rotated thumb key lies beyond it. Shifting every key so its rotated minimum is at
  // the origin makes the viewBox tight, which gives equal margins on all four sides.
  const offset = $derived.by(() => {
    let minX = Infinity,
      minY = Infinity;
    for (const key of rawKeys) {
      const rects = [{ x: 0, y: 0, w: key.w, h: key.h }, ...(key.secondary ? [key.secondary] : [])];
      for (const rect of rects)
        for (const [dx, dy] of [[0, 0], [rect.w, 0], [0, rect.h], [rect.w, rect.h]] as [number, number][]) {
          const p = rotate(key, { x: key.x + rect.x + dx, y: key.y + rect.y + dy });
          minX = Math.min(minX, p.x);
          minY = Math.min(minY, p.y);
        }
    }
    return { x: Number.isFinite(minX) ? minX : 0, y: Number.isFinite(minY) ? minY : 0 };
  });
  const keys = $derived(
    rawKeys.map(
      (key): BoardKeyDto => ({
        ...key,
        x: key.x - offset.x,
        y: key.y - offset.y,
        rx: (key.rx ?? 0) - offset.x,
        ry: (key.ry ?? 0) - offset.y,
      }),
    ),
  );
  const cells = $derived(view?.layers[layer] ?? []);
  function layerName(n: number): string {
    return view?.names.layers[String(n)] || (n === 0 ? "Base" : `L${n}`);
  }
  const noop = (): void => {};
</script>

<div class="mini-board" role="group" aria-label={`Layer ${layer} keyboard preview`}>
  <div class="mini-board-head">
    {#if layers.length > 1}
      <span class="mini-board-layers" role="group" aria-label="Layers with this slot">
        {#each layers as n (n)}<button
            type="button"
            class="use-chip"
            class:active={n === layer}
            aria-pressed={n === layer}
            title={`Layer ${n} · ${layerName(n)}`}
            onclick={() => onlayer?.(n)}>Layer {n}</button
          >{/each}
      </span>
    {:else}
      <span>Layer {layer} · {layerName(layer)}</span>
    {/if}
    <span>{note}</span>
  </div>
  <div class="mini-board-keys" inert>
    <Keyboard
      {keys}
      {cells}
      cursor=""
      selection={highlight}
      locked
      onkeyclick={noop}
      onmarquee={noop}
      onblankclick={noop}
      ondragkey={noop}
      onassign={noop}
      onedit={noop}
      onmenu={noop}
    />
  </div>
</div>

<style>
  /* The main board scales with the viewport (about 70vw wide), so 40vw keeps the mini
     board near 55 to 60 percent of its key size at 1440px and 1040px. */
  .mini-board {
    width: 100%;
    margin-top: var(--space-4);
    padding-top: var(--space-3);
    border-top: 1px solid var(--key-border);
    min-width: 0;
  }
  .mini-board-head {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-2);
    margin-bottom: var(--space-2);
    color: var(--muted);
    font-size: 12px;
  }
  .mini-board-layers {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }
  .mini-board-keys {
    pointer-events: none;
    width: min(100%, 40vw);
    margin: 0 auto;
  }
</style>
