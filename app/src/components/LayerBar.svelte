<script lang="ts">
  import type { DiffLineDto, Names } from "../lib/types";
  import { layerTabName } from "../lib/keymap";
  import { matchShortcut, platformOf } from "../lib/shortcuts";
  import { roving } from "../lib/roving";
  let {
    layerCount,
    current,
    diff,
    onselect,
    onmenu,
    onrename,
    names,
  }: {
    layerCount: number;
    current: number;
    diff: DiffLineDto[];
    onselect: (layer: number) => void;
    onmenu: (layer: number, x: number, y: number) => void;
    onrename: (layer: number) => void;
    names: Names;
  } = $props();
  const changedLayers = $derived(new Set(diff.map((d) => d.layer).filter((l) => l !== null)));
  let nav: HTMLDivElement | undefined = $state();
</script>

<div class="layers" role="tablist" aria-label="Layers" bind:this={nav} use:roving={{ selector: '[role="tab"]', orientation: "horizontal", wrap: false, current: () => nav?.querySelector('[aria-selected="true"]') ?? null, activate: (item) => onselect(Number(item.dataset.layer)) }}>
  {#each Array.from({ length: layerCount }, (_, i) => i) as layer}<button
      role="tab"
      data-layer={layer}
      class:current={layer === current}
      aria-selected={layer === current}
      aria-current={layer === current ? "true" : undefined}
      title={`Layer ${layer}${layer < 10 ? ` · ${layer}` : ""}${changedLayers.has(layer) ? " · changed" : ""}`}
      onclick={() => onselect(layer)}
      oncontextmenu={(e) => {
        e.preventDefault();
        onmenu(layer, e.clientX, e.clientY);
      }}
      onkeydown={(e) => {
        if (matchShortcut(e, ["renameLayer"], platformOf(navigator.platform)) === "renameLayer") {
          e.preventDefault();
          onrename(layer);
        }
        if (matchShortcut(e, ["contextMenu"], platformOf(navigator.platform)) === "contextMenu") {
          e.preventDefault();
          const rect = e.currentTarget.getBoundingClientRect();
          onmenu(layer, rect.left, rect.bottom);
        }
        if ((e.key === "F10" && e.shiftKey) || e.key === "ContextMenu") {
          e.preventDefault();
          const rect = e.currentTarget.getBoundingClientRect();
          onmenu(layer, rect.left, rect.bottom);
        }
      }}
      >{layerTabName(names, layer)}{#if changedLayers.has(layer)}<i class="change-dot tab-change" aria-hidden="true"></i>{/if}<small
        >{layer < 10 ? layer : ""}</small
      ></button
    >{/each}
</div>

<style>
  .layers {
    display: flex;
    gap: 4px;
    padding: 6px 16px;
    overflow-x: auto;
    border-bottom: 1px solid var(--key-border);
  }
  button.current {
    background: var(--selected);
  }
  small {
    margin-left: 8px;
    color: var(--muted);
    font-size: 10px;
  }
</style>
