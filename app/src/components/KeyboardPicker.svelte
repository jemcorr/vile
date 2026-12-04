<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { focusScope } from "../lib/focus";
  import type { DeviceDto } from "../lib/types";

  interface Props {
    /** Open the keyboard as a document, compare the open document with it, or write the document to it. */
    mode: "open" | "compare" | "apply";
    /** The open document's UID; in compare and apply mode other keyboards are not offered. */
    uid?: string | null;
    busy: boolean;
    /** Why the last read failed, shown above the list. */
    error: string;
    onpick: (device: DeviceDto) => void;
    oncancel: () => void;
  }
  let { mode, uid = null, busy, error, onpick, oncancel }: Props = $props();

  let devices: DeviceDto[] | null = $state(null);
  let listError = $state("");
  let listing = $state(false);

  async function list(): Promise<void> {
    listing = true;
    listError = "";
    try {
      devices = await api.listDevices();
    } catch (e) {
      devices = [];
      listError = errorText(e);
    } finally {
      listing = false;
    }
  }
  onMount(() => void list());

  /** UIDs shared by two or more readable keyboards. */
  const sharedUids = $derived.by(() => {
    const seen = new Map<string, number>();
    for (const d of devices ?? []) if (!d.error && d.uid) seen.set(d.uid, (seen.get(d.uid) ?? 0) + 1);
    return new Set([...seen].filter(([, n]) => n > 1).map(([id]) => id));
  });
  function hex(n: number): string {
    return n.toString(16).padStart(4, "0");
  }
  function refusal(d: DeviceDto): string {
    if (d.error) return `Can't read: ${d.error}`;
    if (mode !== "open" && uid && d.uid !== uid) return `Not this layout's keyboard (UID ${d.uid})`;
    return "";
  }
  const title = $derived(
    mode === "open" ? "Open from keyboard" : mode === "compare" ? "Compare with keyboard" : "Write to keyboard",
  );
  const action = $derived(mode === "open" ? "Open" : mode === "compare" ? "Compare" : "Review");
</script>

<div class="picker-overlay">
  <div
    class="picker-dialog"
    role="dialog"
    aria-modal="true"
    aria-label={title}
    tabindex="-1"
    use:focusScope={oncancel}
  >
    <h2>{title}</h2>
    <p class="lead">
      {mode === "apply"
        ? "vile reads the keyboard and shows the plan. Nothing is written until you approve it. Close Vial first."
        : "vile reads the keyboard twice and sends it no change. Close Vial first."}
    </p>
    {#if error}<p class="alert" role="alert">{error}</p>{/if}
    {#if listError}<p class="alert" role="alert">Can't list keyboards: {listError}</p>{/if}
    {#if devices === null}
      <p class="muted">Looking for keyboards…</p>
    {:else if !devices.length && !listError}
      <div class="empty-list">
        <p>No Vial keyboard found.</p>
        <p class="muted">Connect it with a data cable. vile lists keyboards that run Vial firmware.</p>
      </div>
    {:else}
      <ul class="devices" aria-label="Keyboards">
        {#each devices as d (d.path)}
          {@const why = refusal(d)}
          <li class:unusable={!!why}>
            <div class="device-text">
              <span class="device-name">{d.product || "Unnamed keyboard"}</span>
              <span class="device-meta" title={d.serial ?? undefined}
                >{d.uid ? `UID ${d.uid} · ` : ""}{hex(d.vendorId)}:{hex(d.productId)} · {d.path}</span
              >
              {#if why}<span class="device-note">{why}</span>
              {:else if d.uid && sharedUids.has(d.uid)}<span class="device-note"
                  >Another connected keyboard has this UID. Pick by connection.</span
                >{/if}
            </div>
            {#if !why}<button
                class="primary"
                disabled={busy}
                aria-label={`${action} ${d.product || "keyboard"} at ${d.path}`}
                onclick={() => onpick(d)}>{action}</button
              >{/if}
          </li>
        {/each}
      </ul>
    {/if}
    <div class="actions">
      <button disabled={busy || listing} onclick={() => void list()}>Refresh list</button>
      <button onclick={oncancel}>Cancel</button>
    </div>
  </div>
</div>

<style>
  .picker-overlay {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: #0006;
    backdrop-filter: blur(5px);
  }
  .picker-dialog {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: min(520px, calc(100vw - 24px));
    max-height: 80vh;
    overflow: auto;
    padding: var(--space-5);
    background: var(--chrome, var(--bg));
    border: 1px solid var(--edge, var(--key-border));
    border-radius: 14px;
    box-shadow: 0 16px 60px #0004;
  }
  h2 {
    margin: 0;
    font-size: 19px;
    font-weight: 550;
    letter-spacing: -0.4px;
  }
  p {
    margin: 0;
  }
  .lead,
  .muted,
  .device-meta,
  .device-note {
    color: var(--muted);
  }
  .alert {
    color: var(--changed);
  }
  .empty-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3) 0;
  }
  .devices {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .devices li {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3);
    border: 1px solid var(--subtle-edge, var(--key-border));
    border-radius: var(--r-control, 8px);
  }
  .devices li.unusable .device-name {
    color: var(--muted);
  }
  .device-text {
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .device-name {
    font-weight: 550;
  }
  .device-meta {
    overflow: hidden;
    font-family: var(--font-mono, monospace);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .device-note {
    font-size: 12px;
  }
  .primary {
    flex: 0 0 auto;
    padding: var(--space-2) var(--space-3);
    background: var(--fg);
    color: var(--on-primary);
    border-color: transparent;
    font-weight: 550;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
