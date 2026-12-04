<script lang="ts">
  // The keys a macro or tap dance is assigned to, on a mini board. It opens on the layer of
  // the first use; a switcher lists the other layers that hold one. With no key assigned it
  // renders nothing: the SlotUses line above already says so.
  import MiniBoard from "./MiniBoard.svelte";
  import { ui } from "../lib/state.svelte";
  import { usesOf } from "../lib/slots";
  import { useLayers, usesBoard } from "../lib/miniboard";

  let { feature, index }: { feature: "macro" | "tapDance"; index: number } = $props();

  const uses = $derived(usesOf(ui.view, feature, index));
  const layers = $derived(useLayers(uses));
  let chosen: number | null = $state(null);
  const layer = $derived(chosen !== null && layers.includes(chosen) ? chosen : layers[0]);
</script>

{#if layer !== undefined}
  <MiniBoard {...usesBoard(uses, layer)} {layers} onlayer={(n) => (chosen = n)} />
{/if}
