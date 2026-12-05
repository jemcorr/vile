<script lang="ts">
  import { focusScope } from "../lib/focus";
  import { markHandled } from "../lib/native-menu";
  import { KEY_HINTS, SHORTCUT_LIST, formatCombo, matchShortcut, platformOf, type Scope } from "../lib/shortcuts";

  interface Props {
    /** Close the sheet. */
    oncancel: () => void;
  }
  let { oncancel }: Props = $props();

  const platform = platformOf(navigator.platform);
  const mac = platform === "mac";

  const GROUPS: { scope: Scope; heading: string }[] = [
    { scope: "global", heading: "Everywhere" },
    { scope: "board", heading: "Board" },
    { scope: "ribbon", heading: "Layer tabs" },
    { scope: "slots", heading: "Slot lists" },
    { scope: "picker", heading: "Keycode picker" },
    { scope: "dialog", heading: "Dialogs" },
  ];

  interface Row {
    scope: Scope;
    label: string;
    /** Each entry is one key text. Registry rows may have several, shown joined by " or ". */
    keys: string[];
  }

  const ROWS: Row[] = [
    ...SHORTCUT_LIST.map((entry) => ({
      scope: entry.scope,
      label: entry.label,
      keys: (mac ? entry.mac : entry.other).map((combo) => formatCombo(combo, platform)),
    })),
    ...KEY_HINTS.map((hint) => ({
      scope: hint.scope,
      label: hint.label,
      keys: [mac ? hint.keys.mac : hint.keys.other],
    })),
  ];

  let query = $state("");
  const needle = $derived(query.trim().toLowerCase());

  function matchesRow(row: Row): boolean {
    return (
      row.label.toLowerCase().includes(needle) ||
      row.keys.some((key) => key.toLowerCase().includes(needle))
    );
  }

  const groups = $derived(
    GROUPS.map((group) => ({
      heading: group.heading,
      rows: ROWS.filter((row) => row.scope === group.scope && (!needle || matchesRow(row))),
    })).filter((group) => group.rows.length > 0),
  );

  /** Ctrl+/ or ⌘/ closes the sheet, the same key that opened it. */
  function onkeydown(e: KeyboardEvent): void {
    if (matchShortcut(e, ["shortcuts"], platform) === "shortcuts") {
      e.preventDefault();
      // Stop here so the window handler does not reopen the sheet in the same key press.
      e.stopPropagation();
      markHandled("shortcuts");
      oncancel();
    }
  }
</script>

<div class="sheet-scrim" aria-hidden="true" onclick={oncancel}></div>
<div
  class="shortcuts-sheet"
  role="dialog"
  aria-modal="true"
  aria-label="Keyboard shortcuts"
  tabindex="-1"
  use:focusScope={oncancel}
  {onkeydown}
>
  <header class="sheet-head">
    <div class="head-row">
      <h2>Keyboard shortcuts</h2>
      <button class="quiet" onclick={oncancel}>Close</button>
    </div>
    <input
      type="search"
      aria-label="Filter shortcuts"
      placeholder="Filter"
      data-autofocus
      bind:value={query}
    />
  </header>

  <div class="sheet-body">
    {#if groups.length}
      {#each groups as group (group.heading)}
        <section class="group">
          <h3>{group.heading}</h3>
          {#each group.rows as row}
            <div class="shortcut-row">
              <span>{row.label}</span>
              <span class="keys">
                {#each row.keys as key, i}
                  {#if i > 0}<span class="muted"> or </span>{/if}<kbd>{key}</kbd>
                {/each}
              </span>
            </div>
          {/each}
        </section>
      {/each}
    {:else}
      <p class="muted">No shortcuts match.</p>
    {/if}
  </div>

  {#if mac}
    <footer class="sheet-foot">
      <p class="muted">Tab reaches every button only when Keyboard navigation is on in System Settings › Keyboard. ⌃Tab and arrow keys work either way.</p>
    </footer>
  {/if}
</div>

<style>
  .sheet-scrim {
    position: fixed;
    inset: 0;
    z-index: 20;
  }
  .shortcuts-sheet {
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
  .shortcuts-sheet:focus {
    outline: none;
  }
  .sheet-head {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-4) var(--space-4) var(--space-3);
    border-bottom: 1px solid var(--subtle-edge);
  }
  .head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 550;
    letter-spacing: -0.2px;
  }
  h3 {
    margin: var(--space-3) 0 var(--space-1);
    font-size: 11px;
    font-weight: 550;
    color: var(--muted);
  }
  .sheet-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    padding: 0 var(--space-4) var(--space-3);
  }
  .shortcut-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-1) 0;
    border-bottom: 1px solid var(--subtle-edge);
  }
  .keys {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: var(--space-1);
  }
  kbd {
    padding: 0 var(--space-2);
    border: 1px solid var(--edge);
    border-radius: 4px;
    font-family: inherit;
    font-size: 11px;
    white-space: nowrap;
  }
  .sheet-foot {
    padding: var(--space-3) var(--space-4);
    border-top: 1px solid var(--subtle-edge);
  }
  .sheet-foot p {
    margin: 0;
  }
  .muted {
    color: var(--muted);
  }
  .quiet {
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }
</style>
