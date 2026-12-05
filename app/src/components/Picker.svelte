<script lang="ts">
  import { tick, onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import type { KeycodeView, SearchHitDto, KeyParts, ViewModel } from "../lib/types";
  import { startPointerDrag, suppressDragClick } from "../lib/pointer-drag.svelte";
  import { createPendingTracker } from "../lib/pending";
  import { roving } from "../lib/roving";
  import Modifiers from "./Modifiers.svelte";
  let {
    view,
    onchoose,
    choosingBase = false,
    target,
  }: {
    view: ViewModel;
    onchoose: (key: KeycodeView) => void;
    choosingBase?: boolean;
    target: string;
  } = $props();
  const buildLabels: Record<string, string> = {
    MO: "Momentary layer (MO)",
    TO: "Switch layer (TO)",
    TG: "Toggle layer (TG)",
    TT: "Tap toggle layer (TT)",
    OSL: "One-shot layer (OSL)",
    DF: "Default layer (DF)",
    PDF: "Persistent default layer (PDF)",
    LT: "Layer when held, key when tapped (LT)",
    LM: "Layer with modifiers (LM)",
    MT: "Modifier when held, key when tapped (MT)",
    WRAP: "Key with modifiers (WRAP)",
    OSM: "One-shot modifiers (OSM)",
  };
  const buildSummaries: Record<string, string> = {
    MO: "While held",
    TO: "Switch layer",
    TG: "Toggle layer",
    TT: "Hold / tap-toggle",
    OSL: "Next keypress",
    DF: "Until reset",
    PDF: "Save default",
    LT: "Hold layer / tap key",
    LM: "Layer + modifiers",
    MT: "Hold mods / tap key",
    WRAP: "Key + modifiers",
    OSM: "Next keypress",
  };
  const categories = [
    "Basic",
    "Symbols",
    "Numbers and F-keys",
    "Modifiers",
    "Layers",
    "Mouse",
    "Media",
    "Macros",
    "Quantum",
    "Special",
  ];

  let floatingOpen = $state(false);
  let floatingSearching = $state(false);
  let floatingAnchor = $state('');
  let floatingWidth = $state(480);
  let floatingLeft = $state(0);
  let floatingBottom = $state(0);
  let floatingHeight = $state(520);
  let floatingRoot: HTMLElement;
  let searchInput = $state<HTMLInputElement>();
  let floatingTrigger: HTMLButtonElement | null = null;
  let returnFocus: HTMLElement | SVGElement | null = null;
  const shortCategories: Record<string,string> = { 'Numbers and F-keys':'Numbers', 'Modifiers':'Mods' };
  function hidePicker(restore = false): void {
    floatingOpen = false;
    if (restore) {
      if (returnFocus?.isConnected) returnFocus.focus();
      else floatingTrigger?.focus();
    }
    returnFocus = null;
  }
  function windowKeydown(e: KeyboardEvent): void {
    if (e.key !== 'Escape' || !floatingOpen) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    // Escape inside the results grid returns to the search input and keeps the popup open.
    if (floatingRoot?.querySelector('.results')?.contains(document.activeElement)) { searchInput?.focus(); return; }
    hidePicker(true);
  }
  function positionPicker(): void {
    if (!floatingOpen || !floatingTrigger) return;
    const board = (document.querySelector('.board:not(.hidden)') || document.querySelector('.workspace'))?.getBoundingClientRect();
    if (!board) return;
    const trigger = floatingTrigger.getBoundingClientRect();
    const start = Math.max(12, board.left + 12);
    const end = Math.min(window.innerWidth - 12, board.right - 12);
    floatingWidth = Math.max(1, Math.min(480, end - start));
    floatingLeft = Math.max(start, Math.min(trigger.left + trigger.width / 2 - floatingWidth / 2, end - floatingWidth));
    floatingBottom = window.innerHeight - trigger.top + 12;
    floatingHeight = Math.max(0, trigger.top - 24 - Math.max(12, board.top));
  }
  async function showPicker(next: string, trigger: HTMLButtonElement): Promise<void> {
    if (floatingOpen && (next === 'Search' ? floatingSearching : !floatingSearching && category === next) && trigger === floatingTrigger) { hidePicker(); return; }
    returnFocus = null;
    floatingTrigger = trigger;
    floatingAnchor = trigger.dataset.category || 'Search';
    floatingSearching = next === 'Search';
    query = '';
    if (next !== 'Search') { selectCategory(next); query = ''; }
    floatingOpen = true;
    await tick();
    positionPicker();
    searchInput?.focus();
  }
  onMount(() => {
    const open = () => void showPicker('Basic', floatingRoot.querySelector('button[data-category="Basic"]')!);
    const findKeycode = () => {
      // The shortcut that opened the search closes it.
      if (floatingOpen && floatingSearching) {
        hidePicker(true);
        return;
      }
      const active = document.activeElement;
      // From inside the popup, keep where the user came from before it opened.
      const previous = returnFocus;
      void showPicker('Search', floatingRoot.querySelector<HTMLButtonElement>('button.finder-search')!);
      returnFocus = active && floatingRoot.contains(active)
        ? previous
        : active instanceof HTMLElement || active instanceof SVGElement ? active : null;
    };
    const observer = new ResizeObserver(positionPicker);
    const board = document.querySelector('.board');
    if (board) observer.observe(board);
    const workspace = document.querySelector('.workspace');
    if (workspace) observer.observe(workspace);
    observer.observe(floatingRoot);
    window.addEventListener('canvas-find-key', open);
    window.addEventListener('canvas-find-keycode', findKeycode);
    window.addEventListener('resize', positionPicker);
    window.addEventListener('scroll', positionPicker, true);
    return () => {
      observer.disconnect();
      window.removeEventListener('canvas-find-key', open);
      window.removeEventListener('canvas-find-keycode', findKeycode);
      window.removeEventListener('resize', positionPicker);
      window.removeEventListener('scroll', positionPicker, true);
    };
  });
  let category = $state("Basic");
  let query = $state("");
  let hits: SearchHitDto[] = $state([]);
  let error = $state("");
  let searching = $state(false);
  let buildKind = $state("MO");
  let layer = $state(0);
  let mods = $state(8);
  let tap = $state(4);
  let builderBase = $state(false);
  let preview: KeycodeView | null = $state(null);
  let previewError = $state("");
  let previewPending = $state(false);
  // The previous preview stays rendered until the new one arrives. The pending
  // flag turns on only after PENDING_DELAY_MS, so fast edits never flash.
  const previewTracker = createPendingTracker((pending) => (previewPending = pending));
  $effect(() => {
    const search = query;
    const revision = view.revision;
    void revision;
    let current = true;
    searching = true;
    void api
      .searchKeycodes(search, 4096)
      .then((next) => {
        if (current) {
          hits = next;
          searching = false;
          error = "";
        }
      })
      .catch((e) => {
        if (current) {
          error = errorText(e);
          searching = false;
        }
      });
    return () => {
      current = false;
    };
  });
  const visible = $derived(
    hits.filter((hit) => hit.complete && (floatingSearching || hit.category === category)),
  );
  // Enter picks the highlighted tile: the first one until the arrow keys move it.
  let highlight = $state(0);
  $effect(() => {
    void query;
    void ordered;
    highlight = 0;
  });
  function searchKeydown(e: KeyboardEvent): void {
    if (building || !ordered.length) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      highlight = Math.min(Math.max(highlight + step, 0), ordered.length - 1);
      const name = ordered[highlight]!.name;
      queueMicrotask(() =>
        floatingRoot
          ?.querySelector<HTMLElement>(`.results .tile[data-hit="${CSS.escape(name)}"]`)
          ?.scrollIntoView?.({ block: "nearest" }),
      );
    } else if (e.key === "Enter") {
      e.preventDefault();
      const hit = ordered[highlight];
      if (hit) void choose(hit);
    }
  }
  // Search preserves the core's relevance order. Group only category browsing.
  const sections = $derived.by(() => {
    if (query.trim()) return [{ name: "", hits: visible }];
    const groups = new Map<string, SearchHitDto[]>();
    for (const hit of visible) {
      const name = floatingSearching ? hit.category + ' · ' + hit.pickerGroup : hit.pickerGroup;
      const group = groups.get(name);
      if (group) group.push(hit);
      else groups.set(name, [hit]);
    }
    return [...groups].map(([name, hits]) => ({ name, hits }));
  });
  // The tiles in DOM order, which is the order the arrow keys walk.
  const ordered = $derived(sections.flatMap((s) => s.hits));
  const building = $derived(!floatingSearching && !query.trim() && (category === "Layers" || category === "Modifiers"));
  $effect(() => {
    const kind = buildKind;
    const n = layer;
    const bits = mods;
    const base = tap;
    const request = previewTracker.start();
    let parts: KeyParts;
    if (kind === "LT")
      parts = { kind: "tap", base, wrapMods: 0, hold: { kind: "layer", layer: n } };
    else if (kind === "MT")
      parts = { kind: "tap", base, wrapMods: 0, hold: { kind: "mod", mods: bits } };
    else if (kind === "WRAP") parts = { kind: "tap", base, wrapMods: bits, hold: { kind: "none" } };
    else if (kind === "OSM") parts = { kind: "oneShot", mods: bits };
    else if (kind === "LM") parts = { kind: "layerMod", layer: n, mods: bits };
    else {
      const ops = {
        MO: "Mo",
        TO: "To",
        TG: "Tg",
        TT: "Tt",
        OSL: "Osl",
        DF: "Df",
        PDF: "Pdf",
      } as const;
      parts = { kind: "layer", op: ops[kind as keyof typeof ops] ?? "Mo", layer: n };
    }
    void api
      .composeKeycode(parts)
      .then((next) => {
        if (previewTracker.finish(request)) {
          preview = next;
          previewError = "";
        }
      })
      .catch((e) => {
        if (previewTracker.finish(request)) previewError = errorText(e);
      });
    return () => previewTracker.cancel();
  });
  async function choose(hit: SearchHitDto): Promise<void> {
    try {
      const next = await api.keycodeView(hit.name);
      if (builderBase) {
        tap = next.code;
        builderBase = false;
        floatingSearching = false;
        query = '';
        category = ["MT", "WRAP", "OSM"].includes(buildKind) ? "Modifiers" : "Layers";
      } else onchoose(next);
    } catch (e) {
      error = errorText(e);
    }
  }
  function selectCategory(next: string): void {
    category = next;
    if (next === "Layers") buildKind = "MO";
    if (next === "Modifiers") buildKind = "MT";
  }
  function macroTooltip(hit: SearchHitDto): string {
    // The transparent card's main label is the ▽ glyph, so its title leads with the name.
    if (hit.code === 1) return `${hit.pickerLabel}\n${hit.description}\n${hit.name}`;
    const index = Number(hit.name.slice(1));
    return hit.category === "Macros"
      ? `${hit.description}\n${hit.name}\n${view.names.macros[index] ?? ""}\n${view.macros[index]?.actions.map((a) => (a.kind === "text" ? a.text : a.kind === "delay" ? `${a.delay} ms` : `${a.kind} ${a.keys.join(" + ")}`)).join("; ") ?? ""}`
      : `${hit.description}\n${hit.name}`;
  }
</script>

<svelte:window
  onpointerdown={(e) => { if (floatingOpen && e.target instanceof Node && !floatingRoot?.contains(e.target)) hidePicker(); }}
  onkeydown={windowKeydown}
/>
<section class="floating-picker" bind:this={floatingRoot} data-picker-open={floatingOpen} aria-label="Key finder">
  <nav class="floating-category-bar" aria-label="Keycode categories" use:roving={{ selector: "button", orientation: "horizontal", wrap: true }}>
    <button class="finder-search" class:active={floatingOpen && floatingAnchor === 'Search'} aria-label="Search all keycodes" aria-expanded={floatingOpen && floatingAnchor === 'Search'} aria-controls="floating-keycodes" title="Search all keys, names and aliases" onclick={(e) => void showPicker('Search',e.currentTarget)}><svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 4 4"/></svg></button>
    <span class="category-divider"></span>
    {#each categories as name}<button data-category={name} class:active={floatingOpen && floatingAnchor === name} aria-expanded={floatingOpen && floatingAnchor === name} aria-controls="floating-keycodes" title={name === 'Numbers and F-keys' ? 'Numbers and function keys' : name === 'Modifiers' ? 'Modifiers, mod-tap and modifier builders' : name === 'Layers' ? 'Layer keys and layer-tap builders' : name} onclick={(e) => void showPicker(name,e.currentTarget)}>{shortCategories[name] || name}</button>{/each}
  </nav>
  {#if floatingOpen}
  <section id="floating-keycodes" class="picker floating-popup" style:width={floatingWidth + 'px'} style:left={floatingLeft + 'px'} style:bottom={floatingBottom + 'px'} style:--popup-max-height={floatingHeight + 'px'} aria-label="Keycode picker">
    <div class="picker-head"><h2>{floatingSearching ? 'All keycodes' : category}</h2><button class="popup-close" aria-label="Close key picker" title="Close key picker · Esc" onclick={() => hidePicker(true)}>×</button></div>
    <input bind:this={searchInput} type="search" aria-label="Search keycodes" placeholder={floatingSearching ? 'Search all keycodes' : `Search ${category}`} bind:value={query} onkeydown={searchKeydown}/>
    <p class="floating-target">{builderBase ? 'Choose a builder tap key' : choosingBase ? 'Choose the tap action. The hold behavior stays.' : target.startsWith('No picker') ? 'Drag a tile onto a key, or select a key first.' : 'Click to assign. Drag to assign another key.'}</p>
    <div class="floating-body">
  {#if building}
    <div class="builder">
      <label
        >Build <select bind:value={buildKind}
          >{#each category === "Layers" ? ["MO", "TO", "TG", "TT", "OSL", "DF", "PDF", "LT", "LM"] : ["MT", "WRAP", "OSM"] as kind}<option
              value={kind}>{buildLabels[kind]}</option
            >{/each}</select
        ></label
      >
      {#if ["MO", "TO", "TG", "TT", "OSL", "DF", "PDF", "LT", "LM"].includes(buildKind)}<div
          class="layer-buttons"
        >
          {#each Array.from({ length: view.layerCount }, (_, i) => i) as i}<button
              disabled={i > (["LT", "LM"].includes(buildKind) ? 15 : 31)}
              class:active={layer === i}
              onclick={() => (layer = i)}
              >{view.names.layers[i] ? `${view.names.layers[i]} (L${i})` : `Layer ${i}`}</button
            >{/each}
        </div>{/if}
      {#if ["MT", "WRAP", "OSM", "LM"].includes(buildKind)}<Modifiers
          value={mods}
          onchange={(value) => (mods = value)}
        />{/if}
      {#if ["MT", "WRAP", "LT"].includes(buildKind)}<button
          class:active={builderBase}
          onclick={() => {
            builderBase = !builderBase;
            category = "Basic";
          }}>Choose tap key</button
        >{/if}
      {#if preview}<button
          class="tile preview"
          class:pending={previewPending}
          aria-busy={previewPending}
          title={`${preview.tooltip}\n${preview.wire}`}
          onpointerdown={(e) =>
            startPointerDrag(
              e,
              { kind: "keycode", wire: preview!.wire, code: preview!.code },
              preview!.label,
            )}
          onclick={() => {
            if (!suppressDragClick()) onchoose(preview!);
          }}
          ><span>{preview.label.replaceAll("\n", " ")}</span><small
            >{buildSummaries[buildKind]}</small
          ></button
        >{/if}
      {#if previewError}<span role="alert">{previewError}</span>{/if}
      <span class="build-target"
        >{buildLabels[buildKind]}{["MO", "TO", "TG", "TT", "OSL", "DF", "PDF", "LT", "LM"].includes(
          buildKind,
        )
          ? `, target ${view.names.layers[layer] || `layer ${layer}`}`
          : ""}</span
      >
    </div>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
  <p class="search-count" role="status">
    {searching
      ? "Searching…"
      : `${visible.length} results${query.trim() ? ` for “${query.trim()}”` : ""}${floatingSearching ? (query.trim() ? "" : " in all keycodes") : ` in ${category}`}`}
  </p>
  {#if !searching && !error && visible.length === 0}<p>
      {#if floatingSearching}No matching keycodes. Try a name, alias, or wire code.{:else}No matches in {category}. <button type="button" class="search-all" onclick={() => (floatingSearching = true)}>Search all keycodes</button>{/if}
    </p>{/if}
  <div class="results" use:roving={{ selector: ".tile", orientation: "grid", wrap: false, current: () => floatingRoot?.querySelector<HTMLElement>(".results .tile.highlighted") ?? null }}>
    {#each sections as section (section.name)}
      <section class="key-group" aria-label={section.name || "Search results"}>
        {#if section.name}<h3>{section.name}</h3>{/if}
        <div class="tiles">
          {#each section.hits as hit (hit.name)}<button
              class="tile"
              data-hit={hit.name}
              class:highlighted={ordered[highlight] === hit}
              class:no-key={hit.code === 0}
              class:transparent-key={hit.code === 1}
              class:word-label={hit.pickerLabel.length > 5}
              title={macroTooltip(hit)}
              aria-label={`${hit.pickerLabel}. ${hit.description} (${hit.name})`}
              onpointerdown={(e) =>
                startPointerDrag(
                  e,
                  { kind: "keycode", wire: hit.name, code: hit.code },
                  hit.pickerLabel,
                )}
              onclick={() => {
                if (!suppressDragClick()) void choose(hit);
              }}><span class:transparent-glyph={hit.code === 1}>{hit.code === 1 ? "▽" : hit.pickerLabel}</span><small>{hit.summary}</small></button
            >{/each}
        </div>
      </section>
    {/each}
  </div>
    </div>
  </section>
  {/if}
</section>

<style>
  .tile {
    touch-action: none;
  }
  .picker {
    border-top: 1px solid var(--key-border);
    padding: 10px 16px;
    background: var(--bg);
    height: 100%;
    min-height: 0;
    overflow: auto;
    scrollbar-gutter: stable;
  }
  input {
    width: min(280px, 100%);
    min-width: 0;
    flex: 1 1 180px;
  }
  .search-count,
  .build-target {
    color: var(--muted);
    font-size: 12px;
    margin: 6px 0;
  }
  .floating-category-bar,
  .builder,
  .layer-buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    align-items: center;
  }
  .active {
    background: var(--selected);
  }
  .results {
    display: grid;
    gap: 18px;
    padding-bottom: 6px;
  }
  .key-group {
    min-width: 0;
  }
  .key-group h3 {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0 0 8px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.03em;
  }
  .key-group h3::after {
    content: "";
    flex: 1;
    border-top: 1px solid var(--key-border);
    opacity: 0.6;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(128px, 100%), 1fr));
    gap: 7px;
  }
  .tile {
    min-width: 0;
    min-height: 82px;
    padding: 9px 8px;
    display: grid;
    grid-template-rows: minmax(32px, auto) minmax(24px, auto);
    align-content: center;
    justify-items: center;
    gap: 5px;
    border-bottom-width: 3px;
    color: var(--key-fg);
  }
  .tile > span {
    align-self: center;
    max-width: 100%;
    font-size: 19px;
    line-height: 1.15;
    font-weight: 500;
    text-align: center;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .tile.word-label > span {
    font-size: 13px;
  }
  .tile small {
    max-width: 100%;
    color: var(--muted);
    font-size: 10px;
    line-height: 1.2;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .preview {
    width: 160px;
  }
  .preview > span {
    font-size: 14px;
  }
  .preview small {
    font-size: 10px;
  }
  .builder {
    padding-bottom: 10px;
  }
  [role="alert"] {
    color: var(--changed);
  }
</style>
