<script lang="ts">
  import type { KeycodeView, KeyPartsPatch, HoldBehavior } from "../lib/types";
  import { api } from "../lib/api";
  import { pointerDrop } from "../lib/pointer-drag.svelte";
  import Modifiers from "./Modifiers.svelte";
  import { roving } from "../lib/roving";
  import { ui } from "../lib/state.svelte";
  import { PANEL_OF, slotDetail } from "../lib/slots";
  let {
    keys,
    layerCount,
    onpatch,
    onbase,
    choosing = false,
  }: {
    keys: KeycodeView[];
    layerCount: number;
    onpatch: (patch: KeyPartsPatch) => void;
    onbase: () => void;
    choosing?: boolean;
  } = $props();
  function shared<T>(get: (key: KeycodeView) => T): T | null {
    const first = keys[0] ? get(keys[0]) : null;
    return keys.every((key) => JSON.stringify(get(key)) === JSON.stringify(first)) ? first : null;
  }
  const taps = $derived(keys.length > 0 && keys.every((key) => key.parts.kind === "tap"));
  const base = $derived(shared((key) => (key.parts.kind === "tap" ? key.parts.base : null)));
  const wrap = $derived(shared((key) => (key.parts.kind === "tap" ? key.parts.wrapMods : null)));
  const hold = $derived(shared((key) => (key.parts.kind === "tap" ? key.parts.hold : null)));
  const layer = $derived(shared((key) => ("layer" in key.parts ? key.parts.layer : null)));
  const mods = $derived(shared((key) => ("mods" in key.parts ? key.parts.mods : null)));
  const basic = $derived(keys.every((key) => key.parts.kind === "tap" && key.parts.base <= 255));
  const canWrap = $derived(
    taps &&
      basic &&
      keys.every((key) => key.parts.kind === "tap" && key.parts.hold.kind === "none"),
  );
  const canHold = $derived(
    taps && basic && keys.every((key) => key.parts.kind === "tap" && key.parts.wrapMods === 0),
  );
  let baseView: KeycodeView | null = $state(null);
  $effect(() => {
    const code = base;
    let current = true;
    // Keep the previous label until the new one arrives. Only a null base clears it.
    if (code === null) baseView = null;
    else
      void api.keycodeView(`0x${code.toString(16)}`).then((view) => {
        if (current) baseView = view;
      });
    return () => {
      current = false;
    };
  });
  const holdKinds = [
    ["none", "None", "Only the tap action"],
    ["mod", "Mod", "Hold for modifiers, tap for the base"],
    ["layer", "Layer", "Hold for a layer, tap for the base"],
  ] as const;
  function setHold(kind: string): void {
    const value: HoldBehavior =
      kind === "mod"
        ? { kind: "mod", mods: 8 }
        : kind === "layer"
          ? { kind: "layer", layer: 0 }
          : { kind: "none" };
    onpatch({ hold: value });
  }
  const detail = $derived(keys.length === 1 ? slotDetail(ui.view, keys[0]!.code) : null);
  function openSlot(): void {
    if (detail) ui.jump = { kind: "slot", panel: PANEL_OF[detail.feature], index: detail.index };
  }
  let holdGroup: HTMLElement | undefined = $state();
  let holdLayerGrid: HTMLElement | undefined = $state();
  let layerGrid: HTMLElement | undefined = $state();
</script>

<section class="inspector" aria-label="Key inspector">
  <h2 title={keys.length === 1 ? `${keys[0]!.tooltip}\n${keys[0]!.wire}` : undefined}>
    {keys.length === 1 ? keys[0]!.description : `${keys.length} keys selected`}
  </h2>
  {#if detail}<div class="slot-detail"><p class="slot-contents" class:empty={!detail.full}>{detail.full || "Empty"}</p><button type="button" class="quiet-button" aria-label={`Edit ${detail.feature === "macro" ? "macro" : "tap dance"} ${detail.index}`} title={`Open ${detail.feature === "macro" ? "Macro" : "Tap dance"} ${detail.index} in its editor`} onclick={openSlot}>Edit</button></div>{/if}
  {#if keys.length === 1}<details class="keycode-details"><summary>Keycode details</summary><code class="raw">{keys[0]!.wire}</code><p>{keys[0]!.tooltip}</p></details>{/if}
  {#if taps}
    <div class="control">
      <span>Tap action</span><button
        class:active={choosing}
        onclick={onbase}
        title={`${baseView ? `${baseView.tooltip}\n${baseView.wire}\n` : ""}Choose a base from the picker, or drop a tile here`}
        use:pointerDrop={(event) => {
          if (event.payload.kind !== "keycode" || event.payload.code === null) return false;
          onpatch({ base: event.payload.code });
          return true;
        }}>{baseView?.label || (base === null ? "Mixed bases" : "Choose base")}</button
      ><small>{baseView?.description ?? "Each base is preserved"}</small>
    </div>
    <details class="wrap-options hold-options" open={hold !== null && hold.kind !== "none"}
      ><summary>Hold modifier</summary>
      <div class="segmented" role="radiogroup" aria-label="Hold modifier" bind:this={holdGroup} use:roving={{ selector: '[role="radio"]', orientation: "horizontal", wrap: true, current: () => holdGroup?.querySelector('[aria-checked="true"]') ?? null }}>
        {#each holdKinds as [kind, name, hint]}<button
            type="button"
            role="radio"
            aria-checked={hold?.kind === kind}
            class:active={hold?.kind === kind}
            disabled={kind !== "none" && !canHold}
            title={kind !== "none" && !canHold ? "Needs a basic base without a tap modifier" : hint}
            onclick={() => setHold(kind)}>{name}</button
          >{/each}
      </div>
      {#if hold?.kind === "mod"}<Modifiers
          value={hold.mods}
          onchange={(value) =>
            onpatch({ hold: value & 15 ? { kind: "mod", mods: value } : { kind: "none" } })}
        />{/if}
      {#if hold?.kind === "layer"}<div class="layer-buttons" role="group" aria-label="Hold layer" bind:this={holdLayerGrid} use:roving={{ selector: "button", orientation: "grid", wrap: false, current: () => holdLayerGrid?.querySelector('[aria-pressed="true"]') ?? null }}>
        {#each Array.from({ length: Math.min(layerCount, 16) }, (_, i) => i) as i}<button
            aria-pressed={hold.layer === i}
            class:active={hold.layer === i}
            onclick={() => onpatch({ hold: { kind: "layer", layer: i } })}>L{i}</button
          >{/each}
      </div>{/if}
    </details>
    <details class="wrap-options"><summary>Tap modifier</summary><Modifiers
        value={wrap}
        onchange={(wrapMods) => onpatch({ wrapMods })}
        disabled={!canWrap}
        reason={!basic
          ? "Modifiers need a basic base key"
          : !canWrap
            ? "Remove the hold modifier before adding a tap modifier"
            : ""}
      />
    </details>
  {:else if keys.length && keys.every((key) => key.parts.kind === "oneShot" || key.parts.kind === "layerMod")}
    <Modifiers value={mods} onchange={(value) => onpatch({ mods: value })} />
  {:else if keys.some((key) => key.parts.kind === "raw")}
    <p>This numeric encoding is preserved. Choose a picker tile to replace the complete key.</p>
  {:else if keys.length > 1}<p>
      These kinds have no common base or hold fields. A picker tile replaces all selected keys.
    </p>{/if}
  {#if keys.length && keys.every((key) => key.parts.kind === "layer" || key.parts.kind === "layerMod")}
    <div class="layer-buttons" role="group" aria-label="Layer" bind:this={layerGrid} use:roving={{ selector: "button", orientation: "grid", wrap: false, current: () => layerGrid?.querySelector('[aria-pressed="true"]') ?? null }}>
      {#each Array.from({ length: Math.min(layerCount, keys.some((key) => key.parts.kind === "layerMod") ? 16 : 32) }, (_, i) => i) as i}<button
          aria-pressed={layer === i}
          class:active={layer === i}
          onclick={() => onpatch({ layer: i })}>L{i}</button
        >{/each}
    </div>
  {/if}
</section>

<style>
  .inspector {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-bottom: 16px;
    border-bottom: 1px solid var(--key-border);
    margin-bottom: 16px;
  }
  h2 {
    font-size: 16px;
    margin: 0;
  }
  .raw {
    font-family: monospace;
    color: var(--muted);
  }
  .control {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .control > span {
    font-size: 12px;
    color: var(--muted);
  }
  .control > button {
    align-self: flex-start;
    font-size: 20px;
    min-width: 70px;
  }
  .active {
    background: var(--selected);
  }
  .layer-buttons {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  small {
    color: var(--muted);
  }
  .slot-detail {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .slot-contents {
    flex: 1;
    margin: 0;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .slot-contents.empty {
    color: var(--muted);
  }
</style>
