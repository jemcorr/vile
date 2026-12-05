<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { focusScope } from "../lib/focus";
  import { notify } from "../lib/state.svelte";
  import type { JournalDto } from "../lib/types";

  interface Props {
    /** Close the sheet. */
    oncancel: () => void;
  }
  let { oncancel }: Props = $props();

  const DAY_MS = 24 * 60 * 60 * 1000;
  const OLD_DAYS = 30;

  let phase = $state<"loading" | "ready" | "failed">("loading");
  let journals = $state<JournalDto[]>([]);
  let selected = $state<string[]>([]);
  let loadError = $state("");
  let busy = $state(false);

  /** Reloads the list and drops selections that no longer exist. */
  async function load(): Promise<void> {
    phase = "loading";
    try {
      journals = await api.listJournals();
      selected = selected.filter((name) => journals.some((j) => j.name === name));
      loadError = "";
      phase = "ready";
    } catch (e) {
      loadError = errorText(e);
      phase = "failed";
    }
  }
  void load();

  const chosen = $derived(journals.filter((j) => selected.includes(j.name)));
  const chosenBytes = $derived(chosen.reduce((sum, j) => sum + j.bytes, 0));
  const hasInterrupted = $derived(chosen.some((j) => !j.finished));

  function toggle(name: string): void {
    selected = selected.includes(name)
      ? selected.filter((n) => n !== name)
      : [...selected, name];
  }

  /** Selects finished journals older than 30 days. Interrupted ones are never selected. */
  function selectOld(): void {
    const cutoff = Date.now() - OLD_DAYS * DAY_MS;
    selected = journals
      .filter((j) => j.finished && j.createdMs < cutoff)
      .map((j) => j.name);
  }

  async function moveToTrash(): Promise<void> {
    if (!chosen.length || busy) return;
    busy = true;
    const names = chosen.map((j) => j.name);
    try {
      const moved = await api.trashJournals(names);
      await load();
      notify(`Moved ${moved} ${moved === 1 ? "journal" : "journals"} to the Trash`);
    } catch (e) {
      await load();
      notify(errorText(e), true);
    } finally {
      busy = false;
    }
  }

  function count(n: number, one: string, many: string): string {
    return `${n} ${n === 1 ? one : many}`;
  }
  /** Sizes in KB or MB with one decimal place. */
  function size(bytes: number): string {
    return bytes >= 1024 * 1024
      ? `${(bytes / (1024 * 1024)).toFixed(1)} MB`
      : `${(bytes / 1024).toFixed(1)} KB`;
  }
</script>

<div class="sheet-scrim" aria-hidden="true" onclick={oncancel}></div>
<div
  class="journals-sheet"
  role="dialog"
  aria-modal="true"
  aria-label="Journals"
  tabindex="-1"
  use:focusScope={oncancel}
>
  <header class="sheet-head">
    <h2>Journals</h2>
    <p class="muted">Each write to a keyboard keeps a journal of what the keyboard held before it. Cleaning up moves them to the Trash.</p>
  </header>

  <div class="sheet-body">
    {#if phase === "loading"}
      <p class="muted" role="status">Loading journals…</p>
    {:else if phase === "failed"}
      <p class="alert" role="alert">{loadError}</p>
    {:else if !journals.length}
      <p class="muted" role="status">No journals.</p>
    {:else}
      <div class="bulk">
        <button class="quiet" onclick={selectOld}>Select older than {OLD_DAYS} days</button>
        <button class="quiet" onclick={() => (selected = [])}>Select none</button>
      </div>
      <ul class="journal-rows">
        {#each journals as j (j.name)}
          <li>
            <label class="journal-row">
              <input type="checkbox" checked={selected.includes(j.name)} onchange={() => toggle(j.name)} />
              <span class="when">{new Date(j.createdMs).toLocaleString()}</span>
              <span class="product">{j.product}</span>
              <span class="muted">{count(j.steps, "change", "changes")}</span>
              <span class="muted">{size(j.bytes)}</span>
              {#if !j.finished}<span
                  class="tag alert-tag"
                  title="This write did not finish. Its journal holds what the keyboard held before it.">Interrupted</span
                >{/if}
              {#if !j.readable}<span class="tag">Unreadable</span>{/if}
            </label>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <footer class="sheet-foot">
    <p class="consequence">{chosen.length} selected · {size(chosenBytes)}</p>
    <div class="sheet-actions">
      {#if hasInterrupted}<p class="alert small">Includes an interrupted write. You may need it to restore the keyboard.</p>{/if}
      <button class="quiet" onclick={oncancel}>Cancel</button>
      <button class="sheet-primary" disabled={!chosen.length || busy} onclick={moveToTrash}>Move to Trash</button>
    </div>
  </footer>
</div>

<style>
  .sheet-scrim {
    position: fixed;
    inset: 0;
    z-index: 20;
  }
  .journals-sheet {
    position: fixed;
    z-index: 21;
    top: calc(60px + var(--space-2));
    right: max(var(--space-5), calc((100vw - 1920px) / 2 + var(--space-5)));
    width: min(560px, calc(100vw - 2 * var(--space-4)));
    max-height: calc(100vh - 60px - var(--space-2) - var(--space-5));
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--chrome);
    border: 1px solid var(--edge);
    border-radius: var(--r-panel);
    box-shadow: 0 12px 30px #0004;
    color: var(--fg);
    font-size: 12px;
  }
  .journals-sheet:focus {
    outline: none;
  }
  .sheet-head {
    padding: var(--space-4) var(--space-4) var(--space-3);
    border-bottom: 1px solid var(--subtle-edge);
  }
  h2 {
    margin: 0 0 var(--space-1);
    font-size: 15px;
    font-weight: 550;
    letter-spacing: -0.2px;
  }
  .sheet-head p {
    margin: 0;
  }
  .sheet-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    padding: var(--space-3) var(--space-4);
  }
  .bulk {
    display: flex;
    gap: var(--space-2);
    margin-bottom: var(--space-2);
  }
  .journal-rows {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .journal-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--subtle-edge);
  }
  .when {
    font-weight: 550;
  }
  .product {
    flex: 1 1 auto;
  }
  .tag {
    padding: 0 var(--space-2);
    border: 1px solid var(--edge);
    border-radius: 9px;
    font-size: 11px;
  }
  .alert-tag,
  .alert,
  .small {
    color: var(--changed);
  }
  .small {
    font-size: 12px;
  }
  .muted {
    color: var(--muted);
  }
  .alert {
    margin: 0;
  }
  .sheet-foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-top: 1px solid var(--subtle-edge);
  }
  .consequence {
    margin: 0;
    color: var(--muted);
  }
  .sheet-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-left: auto;
  }
  .sheet-actions .alert {
    flex-basis: 100%;
    text-align: right;
  }
  .quiet {
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }
  .sheet-primary {
    background: var(--fg);
    color: var(--on-primary);
    border-color: transparent;
    padding: var(--space-2) var(--space-3);
    font-weight: 550;
  }
  .sheet-primary:hover:not(:disabled) {
    opacity: 0.86;
    background: var(--fg);
  }
  @media (max-width: 760px) {
    .journals-sheet {
      right: var(--space-4);
    }
  }
</style>
