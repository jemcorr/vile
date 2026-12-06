<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api, errorText } from "./lib/api";
  import { notify, ui, setView } from "./lib/state.svelte";
  import { PENDING_DELAY_MS } from "./lib/pending";
  import { effectiveTheme, nextThemeMode, readThemeMode, writeThemeMode, type ThemeMode } from "./lib/theme";
  import { neighbor } from "./lib/grid";
  import { emptyMatrixCells, matrixGeometry, readBoardView, writeBoardView, type BoardView } from "./lib/matrix";
  import { actionFor, isMacPlatform, layerTabName, type Action } from "./lib/keymap";
  import { cycle, entryPoint, mainRegion, regionElements, regionOf, type Focusable, type RegionId } from "./lib/regions";
  import { formatShortcut, matchShortcut, platformOf } from "./lib/shortcuts";
  import { buildNativeMenu, markHandled, type MenuHost } from "./lib/native-menu";
  import { nextStep, readZoom, writeZoom, type ZoomSetting } from "./lib/zoom";
  import { keyboardRange, matrixRange } from "./lib/range";
  import { COMMANDS, commandReason } from "./lib/palette";
  import { setFocusFallback } from "./lib/focus";
  import KeyboardPicker from "./components/KeyboardPicker.svelte";
  import ApplySheet from "./components/ApplySheet.svelte";
  import { WRITE_RUNNING_TEXT, findKeyboard } from "./lib/apply";
  import { PANELS, type Panel } from "./lib/modes";
  import { comboOverlays } from "./lib/combos";
  import { slotDetail } from "./lib/slots";
  import { changeCount, changeGroups, compareErrorText, type ChangeJump } from "./lib/changes";
  import { renderLayerSheet } from "./lib/layer-export";
  import {
    checkForUpdates,
    configureUpdater,
    requestRestart,
    restartToUpdate,
    setAutoChecks,
    startAutoChecks,
    updateReason,
    updater,
  } from "./lib/updater.svelte";
  import type {
    OpDto,
    DeviceDto,
    DiffBase,
    KeycodeView,
    KeyPartsPatch,
    MacroActionDto,
    TapDanceDto,
    KeyOverrideDto,
    AltRepeatDto,
  } from "./lib/types";
  import Keyboard from "./components/Keyboard.svelte";
  import ResizeHandle from "./components/ResizeHandle.svelte";
  import LayerBar from "./components/LayerBar.svelte";
  import { roving } from "./lib/roving";
  import Picker from "./components/Picker.svelte";
  import DragPreview from "./components/DragPreview.svelte";
  import Inspector from "./components/Inspector.svelte";
  import KeycodeInput from "./components/KeycodeInput.svelte";
  import ChangesSheet from "./components/ChangesSheet.svelte";
  import JournalsSheet from "./components/JournalsSheet.svelte";
  import ShortcutsSheet from "./components/ShortcutsSheet.svelte";
  import Palette from "./components/Palette.svelte";
  import ComboEditor from "./components/ComboEditor.svelte";
  import MacroEditor from "./components/MacroEditor.svelte";
  import TapDanceEditor from "./components/TapDanceEditor.svelte";
  import KeyOverrideEditor from "./components/KeyOverrideEditor.svelte";
  import AltRepeatEditor from "./components/AltRepeatEditor.svelte";
  import Field from "./components/Field.svelte";
  import { focusScope } from "./lib/focus";
  import Icon from "./components/Icon.svelte";
  let canvasPanel = $state(false);
  let workspaceSwitcher: HTMLElement | undefined = $state();
  let boardZoom: ZoomSetting = $state(readZoom());
  let boardScale = $state(1);
  function setZoom(z: ZoomSetting): void {
    boardZoom = z;
    writeZoom(z);
  }
  const canvasPanelNames: Record<string, string> = { combos:'Combos', macros:'Macros', tapDances:'Tap dances', keyOverrides:'Key overrides', altRepeat:'Alt repeat' };
  const canvasLedes: Record<string, string> = { combos: 'Press several keys together to send a different key.', macros: 'Send a sequence of keys or text from one key.', tapDances: 'Give one key different actions for tap, hold and double tap.', keyOverrides: "Replace a key when it's pressed with certain modifiers.", altRepeat: 'Choose what the Alt Repeat key sends after each key.' };
  onMount(() => { const useBoard = () => { canvasPanel = false; ui.sideVisible = true; void tick().then(() => document.querySelector<HTMLElement>('.board [data-key-id][tabindex="0"]')?.focus()); }; const renameMacro = (event: CustomEvent<number>) => { const index = event.detail; rename = { kind: 'macro', index, name: ui.view?.names.macros[index] ?? '' }; }; window.addEventListener('canvas-board-triggers', useBoard); window.addEventListener('canvas-rename-macro', renameMacro as EventListener); return () => { window.removeEventListener('canvas-board-triggers', useBoard); window.removeEventListener('canvas-rename-macro', renameMacro as EventListener); }; });
  onMount(() => {
    const remember = (event: FocusEvent) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const id = regionOf(target, regionElements(document, canvasPanel));
      if (id && (target instanceof HTMLElement || target instanceof SVGElement)) remembered.set(id, target);
    };
    document.addEventListener('focusin', remember);
    return () => document.removeEventListener('focusin', remember);
  });
  let canvasBoardMenu = $state(false);
  const canvasMenuLabels: Record<string, string> = { clearKeys: 'Clear keys', transparentKeys: 'Make transparent', copyKeys: 'Copy', cutKeys: 'Cut', pasteKeys: 'Paste', swapKeys: 'Swap with…', editKey: 'Type keycode…', renameLayer: 'Rename…', copyLayer: 'Copy layer', pasteLayer: 'Paste layer', clearLayer: 'Clear layer', transparentLayer: 'Make layer transparent', swapLayer: 'Swap layer with…', moveLayer: 'Move layer to…', mirrorLeftToRight: 'Mirror left to right', mirrorRightToLeft: 'Mirror right to left', mirrorSwap: 'Swap halves' };
  let viewportWidth = $state(1280);
  let viewportHeight = $state(820);
  const INSPECTOR_WIDTH = 280;
  // 390 was the old default, saved for every viewer whether or not they resized; read it as unset.
  const OLD_INSPECTOR_WIDTH = 390;
  function savedPanelSizes(): { side: number; picker: number } {
    try {
      const saved = JSON.parse(localStorage.getItem("vile.panelSizes") ?? "null");
      return {
        side:
          typeof saved?.side === "number" && Number.isFinite(saved.side) && saved.side !== OLD_INSPECTOR_WIDTH
            ? Math.max(240, saved.side)
            : INSPECTOR_WIDTH,
        picker:
          typeof saved?.picker === "number" && Number.isFinite(saved.picker)
            ? Math.max(120, saved.picker)
            : 240,
      };
    } catch {
      return { side: INSPECTOR_WIDTH, picker: 240 };
    }
  }
  let panelSizes = $state(savedPanelSizes());
  // The Keymap inspector is a floating card: 240 to 320 px, never wider than the window less 2 x 16 px.
  const sideMax = $derived(Math.max(240, Math.min(320, viewportWidth - 32)));
  const pickerMax = $derived(Math.max(120, viewportHeight - 240));
  const sideWidth = $derived(Math.min(panelSizes.side, sideMax));
  function readFlag(key: string): boolean {
    try {
      return localStorage.getItem(key) === "true";
    } catch {
      return false;
    }
  }
  let inspectorCollapsed = $state(readFlag("vile.inspectorCollapsed"));
  function setInspectorCollapsed(value: boolean): void {
    inspectorCollapsed = value;
    try {
      localStorage.setItem("vile.inspectorCollapsed", String(value));
    } catch {
      /* the card still works for this session */
    }
  }
  // A collapsed pill sits on the layer ribbon's row. Where the ribbon reaches the pill, the pill moves
  // to the row below the ribbon and floats over the board. The card never changes the board's fit.
  let workspaceEl: HTMLElement | undefined = $state();
  let asideEl: HTMLElement | undefined = $state();
  let pillTop: number | null = $state(null);
  // Client rectangles of the things drawn over the board, for revealing the cursor key.
  function boardOccluders(): { l: number; t: number; r: number; b: number }[] {
    const out: { l: number; t: number; r: number; b: number }[] = [];
    const add = (el: Element | null | undefined) => {
      if (!el) return;
      const q = el.getBoundingClientRect();
      if (q.width > 0 && q.height > 0) out.push({ l: q.left, t: q.top, r: q.right, b: q.bottom });
    };
    if (!canvasPanel) add(asideEl);
    add(workspaceEl?.querySelector(".floating-category-bar"));
    add(workspaceEl?.querySelector(".floating-popup"));
    add(workspaceEl?.querySelector(".zoom-controls"));
    return out;
  }
  function collapsedTop(): number | null {
    if (!workspaceEl || !asideEl || canvasPanel || !inspectorCollapsed) return null;
    const ribbonEl = workspaceEl.querySelector<HTMLElement>(".canvas-layer-switcher .layers");
    if (!ribbonEl) return null;
    const ws = workspaceEl.getBoundingClientRect();
    const pill = asideEl.getBoundingClientRect();
    const ribbon = ribbonEl.getBoundingClientRect();
    // Test the pill on its own row (top inset --space-4), so the result does not depend on where it is now.
    const rowTop = ws.top + 16;
    const rowBottom = rowTop + pill.height;
    const pillLeft = ws.right - 16 - pill.width;
    const onRibbon =
      ribbon.right > pillLeft - 8 && ribbon.top < rowBottom && ribbon.bottom > rowTop;
    if (!onRibbon) return null;
    return ribbon.bottom - ws.top + 8;
  }
  $effect(() => {
    void viewportWidth;
    void inspectorCollapsed;
    void canvasPanel;
    void ui.selection.length;
    void ui.layer;
    void ui.view;
    void boardView;
    const top = untrack(collapsedTop);
    untrack(() => {
      pillTop = top;
    });
  });
  const pickerHeight = $derived(Math.min(panelSizes.picker, pickerMax));
  $effect(() => {
    const saved = JSON.stringify(panelSizes);
    try {
      localStorage.setItem("vile.panelSizes", saved);
    } catch {
      /* Editing still works without preference storage. */
    }
  });
  // Theme: the stored mode (system, light or dark) resolves to the effective theme on
  // <html data-theme>, which the stylesheets and the PNG export read.
  let themeMode: ThemeMode = $state(readThemeMode());
  // Board view: the physical layout, or the electrical matrix. Per viewer, never saved to the layout.
  let boardView: BoardView = $state(readBoardView());
  const matrixKeys = $derived(ui.view?.board ? matrixGeometry(ui.view.board.keys) : []);
  const matrixEmpties = $derived(ui.view?.board ? emptyMatrixCells(ui.view.board.keys) : []);
  function setBoardView(view: BoardView): void {
    boardView = view;
    writeBoardView(view);
  }
  const systemDark = typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)") : null;
  let prefersDark = $state(systemDark?.matches ?? true);
  $effect(() => {
    if (!systemDark) return;
    const update = () => (prefersDark = systemDark.matches);
    systemDark.addEventListener("change", update);
    return () => systemDark.removeEventListener("change", update);
  });
  $effect(() => {
    document.documentElement.dataset.theme = effectiveTheme(themeMode, prefersDark);
  });
  const themeIcon = $derived(themeMode === "system" ? "half" : themeMode === "light" ? "sun" : "moon");
  const themeLabel = $derived(
    themeMode === "system"
      ? "Theme: system (click for light)"
      : themeMode === "light"
        ? "Theme: light (click for dark)"
        : "Theme: dark (click for system)",
  );
  function cycleTheme(): void {
    themeMode = nextThemeMode(themeMode);
    writeThemeMode(themeMode);
  }
  let busy = $state(false);
  // Shows the busy toast only when a call is still running after PENDING_DELAY_MS.
  let busyShown = $state(false);
  $effect(() => {
    if (!busy) {
      busyShown = false;
      return;
    }
    const timer = setTimeout(() => (busyShown = true), PENDING_DELAY_MS);
    return () => clearTimeout(timer);
  });
  let toastVisible = $state(false);
  $effect(() => {
    void ui.messageSeq;
    if (!ui.message) {
      toastVisible = false;
      return;
    }
    toastVisible = true;
    if (ui.messageError || ui.messageSticky) return;
    const timer = setTimeout(() => (toastVisible = false), ui.messageAction ? 6000 : 3000);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    const target = ui.jump;
    if (!target) return;
    ui.jump = null;
    untrack(() => jump(target));
  });
  function runToastAction(): void {
    const action = ui.messageAction;
    if (!action) return;
    if ("run" in action) action.run();
    else ui.jump = action.jump;
    toastVisible = false;
  }
  async function refreshGeometry(): Promise<void> {
    try {
      setView(await api.refreshDefinition());
    } catch (e) {
      notify("Keyboard definition not refreshed", true, null, errorText(e));
    }
  }
  let menu: { kind: "keys" | "layer"; x: number; y: number } | null = $state(null);
  let layerAction: string | null = $state(null);
  let review: { revision: number; saveAs: boolean; error: string; focusSave: boolean } | null = $state(null);
  let unsaved: "open" | "openKeyboard" | "close" | "restart" | null = $state(null);
  let afterSave: "open" | "openKeyboard" | "close" | "restart" | null = $state(null);
  /** The keyboard picker: what a pick does, whether unsaved changes were discarded, and the last read error. */
  let picker: { mode: "open" | "compare" | "apply"; discard: boolean; error: string } | null = $state(null);
  /** The keyboard the open layout is being written to, while the apply sheet is open. */
  let applying: { path: string; name: string } | null = $state(null);
  /** A write to the keyboard runs: closing, quitting and restarting wait for it. */
  let writing = $state(false);
  /** The journal clean-up sheet is open. */
  let cleaningJournals = $state(false);
  /** The keyboard shortcuts sheet is open. */
  let showingShortcuts = $state(false);
  let rename: { kind: "layer" | "macro" | "combo"; index: number; name: string } | null =
    $state(null);
  // Whether the pointer went down on the rename scrim, so a drag out of the name field does not cancel.
  let renamePress = false;
  let blankPress: { pointer: number; x: number; y: number; moved: boolean } | null = null;
  function blankTarget(e: PointerEvent): boolean {
    if (document.querySelector("[data-picker-open=true]") || (e.target instanceof Element && e.target.closest(".floating-picker"))) return false;
    if (
      review ||
      unsaved ||
      rename ||
      layerAction ||
      ui.mode === "insert" ||
      ui.mode === "palette" ||
      !(e.target instanceof Element) ||
      !e.target.matches(
        ".app,.toolbar,.spacer,.layers,.workspace,.board,.board-heading,.keyboard-viewport,aside,.panels,.picker-dock,.picker,.picker-head,.tiles",
      )
    )
      return false;
    const target = e.target;
    if (target instanceof HTMLElement) {
      const rect = target.getBoundingClientRect();
      if (
        (target.offsetWidth > target.clientWidth && e.clientX >= rect.left + target.clientWidth) ||
        (target.offsetHeight > target.clientHeight && e.clientY >= rect.top + target.clientHeight)
      )
        return false;
    }
    return true;
  }
  const compact = $derived(viewportWidth < 900);
  const drafts = $derived(Object.values(ui.drafts).some(Boolean));
  configureUpdater({
    hasUnsavedWork: () => Boolean(ui.view?.dirty) || drafts,
    openRestartDialog: () => (unsaved = "restart"),
    writeInProgress: () => writing,
  });
  $effect(() => (updater.autoChecks ? startAutoChecks() : undefined));
  const keyboardName = $derived(ui.view?.keyboard?.product || "the keyboard");
  const fileName = $derived(
    ui.view?.path?.split(/[\\/]/).pop() || (ui.view?.keyboard ? keyboardName : "this layout"),
  );
  const groups = $derived(ui.view ? changeGroups(ui.view) : []);
  const total = $derived(changeCount(groups));
  const git = $derived(ui.view?.diffBase === "git");
  const device = $derived(ui.view?.diffBase === "device");
  const countText = $derived(
    device
      ? total
        ? `${total} vs keyboard`
        : "Matches keyboard"
      : git
      ? total
        ? `${total} since commit`
        : "Matches commit"
      : total
        ? `${total} ${total === 1 ? "change" : "changes"}`
        : "No changes",
  );
  const countTitle = $derived(
    device
      ? total
        ? `Differences from ${keyboardName} as last read. ${ui.view?.dirty ? "Some edits are not saved yet." : ""} Click to review.`
        : `Matches ${keyboardName} as last read.${ui.view?.dirty ? " Not saved yet." : ""}`
      : git
      ? total
        ? `Changes since the last Git commit. ${ui.view?.dirty ? "Some are not saved yet." : "All of them are saved."} Click to review.`
        : `Matches the last Git commit.${ui.view?.dirty ? " Not saved yet." : ""}`
      : total
        ? "Changes since the last save. Click to review."
        : "Nothing changed since the last save.",
  );
  const legendTitle = $derived(
    device
      ? `A dot marks what differs from ${keyboardName} as last read.`
      : `A dot marks what differs from ${fileName} ${git ? "in the last Git commit" : "as last saved"}.`,
  );
  const keyboardTitle = $derived.by(() => {
    const k = ui.view?.keyboard;
    if (!k) return undefined;
    const at = new Date(k.readAtMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    return `Read from ${k.product || "keyboard"} (${k.path}) at ${at}: ${k.requests} read requests in ${(k.durationMs / 1000).toFixed(1)} s. Nothing was written to it.`;
  });
  const cells = $derived(ui.view?.layers[ui.layer] ?? []);
  const encoderPaths = $derived.by(() =>
    Object.keys(ui.view?.keycodes ?? {}).filter((path) =>
      path.startsWith(`encoder_layout[${ui.layer}]`),
    ),
  );
  const visibleEncoderPaths = $derived.by(() => {
    const visible = ui.view?.board?.encoderIndices;
    if (!Array.isArray(visible)) return encoderPaths;
    return encoderPaths.filter((path) => {
      const match = /^encoder_layout\[\d+\]\[(\d+)\]/.exec(path);
      return match !== null && visible.includes(Number(match[1]));
    });
  });
  function encoderLabel(path: string): string {
    const match = /^encoder_layout\[\d+\]\[(\d+)\]\[(\d+)\]$/.exec(path);
    if (!match) return path;
    return `Knob ${Number(match[1]) + 1} ${match[2] === "0" ? "counterclockwise" : "clockwise"}`;
  }
  const activeFeaturePath = $derived(
    ui.sideVisible &&
      ui.inspectorPaths.length === 1 &&
      (ui.inspectorPaths[0]?.startsWith(
        `${ui.panel === "combos" ? "combo" : ui.panel === "macros" ? "macro" : ui.panel === "tapDances" ? "tap_dance" : ui.panel === "keyOverrides" ? "key_override" : ui.panel === "altRepeat" ? "alt_repeat" : "__none__"}[`,
      ) ||
        ui.inspectorPaths[0]?.startsWith(`encoder_layout[${ui.layer}]`))
      ? ui.inspectorPaths
      : [],
  );
  const selectedPaths = $derived(
    activeFeaturePath.length
      ? activeFeaturePath
      : cells.filter((cell) => ui.selection.includes(cell.id)).map((cell) => cell.path),
  );
  const targetLabel = $derived.by(() => {
    if (ui.comboEditing !== null && activeFeaturePath[0] !== `combo[${ui.comboEditing}][4]`)
      return `Select combo ${ui.comboEditing} output field for picker assignment`;
    if (activeFeaturePath.length) {
      const path = activeFeaturePath[0]!;
      if (path.startsWith("encoder_layout")) return `Encoder on layer ${ui.layer}: ${path}`;
      const combo = /^combo\[(\d+)\]\[(\d+)\]$/.exec(path);
      if (combo)
        return `Combo ${combo[1]} ${combo[2] === "4" ? "output" : `trigger ${Number(combo[2]) + 1}`}`;
      const macro = /^macro\[(\d+)\]\[(\d+)\]\[(\d+)\]$/.exec(path);
      if (macro) return `Macro ${macro[1]}, action ${Number(macro[2]) + 1}, key ${macro[3]}`;
      const dance = /^tap_dance\[(\d+)\]\[(\d+)\]$/.exec(path);
      if (dance)
        return `Tap dance ${dance[1]} ${["tap", "hold", "double tap", "tap and hold"][Number(dance[2])] ?? path}`;
      const override = /^key_override\[(\d+)\]\.(trigger|replacement)$/.exec(path);
      if (override) return `Override ${override[1]} ${override[2]}`;
      const repeat = /^alt_repeat_key\[(\d+)\]\.(keycode|alt_keycode)$/.exec(path);
      if (repeat)
        return `Alt repeat ${repeat[1]} ${repeat[2] === "keycode" ? "key" : "alternate key"}`;
      return `Feature field: ${path}`;
    }
    const selected = cells.filter((cell) => ui.selection.includes(cell.id));
    if (!selected.length) return "No picker target selected";
    return selected.length === 1
      ? `Board key on layer ${ui.layer}: ${selected[0]!.id}`
      : `${selected.length} board keys on layer ${ui.layer}`;
  });
  function switchPanel(panel: Panel): void {
    canvasPanel = true;
    ui.panel = panel;
    ui.inspectorPaths = [];
    ui.baseTarget = false;
    ui.comboEditing = null;
  }
  function showKeymap(): void {
    canvasPanel = false;
    ui.inspectorPaths = [];
    ui.baseTarget = false;
    ui.comboEditing = null;
  }
  function openPanel(panel: Panel): void {
    switchPanel(panel);
    ui.sideVisible = true;
  }
  function finishTriggers(): void {
    const index = ui.comboEditing;
    ui.comboEditing = null;
    if (index === null) return;
    switchPanel("combos"); ui.sideVisible = true;
    void tick().then(() => document.querySelector<HTMLElement>(`.slot-cell[data-feature-slot-kind="combo"][data-feature-slot-index="${index}"]`)?.focus());
  }
  // Each region remembers the element last focused inside it, and returns to it.
  const remembered = new Map<RegionId, Focusable>();
  function focusRegion(step: 1 | -1): void {
    const regions = regionElements(document, canvasPanel);
    let current: RegionId | null = regionOf(document.activeElement, regions) ?? mainRegion(canvasPanel);
    for (let tries = 0; tries < regions.length; tries++) {
      const next = cycle(regions, current, step);
      if (!next) return;
      const target = entryPoint(next.id, next.el, remembered.get(next.id));
      if (target) {
        target.focus();
        return;
      }
      current = next.id;
    }
  }
  function focusMain(): void {
    void tick().then(() => {
      const id = mainRegion(canvasPanel);
      const region = regionElements(document, canvasPanel).find((candidate) => candidate.id === id);
      if (!region) return;
      entryPoint(id, region.el, remembered.get(id))?.focus();
    });
  }
  function showWorkspace(n: number): void {
    if (n === 1) showKeymap();
    else openPanel(PANELS[n - 2]!);
    focusMain();
  }
  const inspected = $derived(
    selectedPaths.map((path) => ui.view?.keycodes[path]).filter((key): key is KeycodeView => !!key),
  );
  const activeCombo = $derived(ui.view?.combos.find((combo) => combo.index === ui.comboEditing));
  const comboSelection = $derived(
    activeCombo
      ? cells
          .filter(
            (cell) =>
              activeCombo.keys.some(
                (wire) =>
                  ui.view?.keycodes[
                    `combo[${activeCombo.index}][${activeCombo.keys.indexOf(wire)}]`
                  ]?.code === cell.code,
              ) && cell.code !== 0,
          )
          .map((cell) => cell.id)
      : ui.selection,
  );
  const menuCommands = $derived(
    COMMANDS.filter((command) =>
      menu?.kind === "keys"
        ? [
            "clearKeys",
            "transparentKeys",
            "copyKeys",
            "cutKeys",
            "pasteKeys",
            "swapKeys",
            "editKey",
          ].includes(command.id)
        : [
            "renameLayer",
            "copyLayer",
            "pasteLayer",
            "clearLayer",
            "transparentLayer",
            "swapLayer",
            "moveLayer",
            "mirrorLeftToRight",
            "mirrorRightToLeft",
            "mirrorSwap",
          ].includes(command.id),
    ),
  );
  function resetDocument(): void {
    ui.generation += 1;
    ui.layer = 0;
    ui.anchor = null;
    ui.selection = [];
    ui.inspectorPaths = [];
    ui.baseTarget = false;
    ui.comboEditing = null;
    ui.drafts = {};
    ui.draftMacro = null;
    ui.revealMacro = null;
    ui.swapMark = null;
  }
  async function refresh(): Promise<boolean> {
    try {
      setView(await api.getView());
      return true;
    } catch (e) {
      notify(errorText(e), true);
      return false;
    }
  }
  async function apply(op: OpDto, done = "Updated"): Promise<boolean> {
    if (busy) return false;
    busy = true;
    try {
      setView(await api.applyOp(op));
      notify(ui.view?.warnings.length ? ui.view.warnings.join("; ") : done);
      return true;
    } catch (e) {
      notify(errorText(e), true);
      return false;
    } finally {
      busy = false;
    }
  }
  async function change(
    call: () => Promise<import("./lib/types").ViewModel | null>,
  ): Promise<void> {
    if (busy) return;
    busy = true;
    try {
      const view = await call();
      if (view) setView(view);
    } catch (e) {
      notify(errorText(e), true);
    } finally {
      busy = false;
    }
  }
  function reason(id: string): string {
    const updates = updateReason(id);
    if (updates) return updates;
    return busy
      ? "An operation is in progress"
      : commandReason(id, ui.view, ui.selection.length > 0);
  }
  function selectLayer(layer: number): void {
    ui.layer = layer;
    ui.anchor = null;
    ui.selection = [];
    ui.inspectorPaths = [];
    ui.baseTarget = false;
    ui.comboEditing = null;
  }
  function onkeyclick(id: string, toggle: boolean): void {
    if (ui.comboEditing === null) canvasPanel = false;
    const cell = cells.find((cell) => cell.id === id);
    if (!cell) return;
    if (ui.comboEditing !== null && activeCombo) {
      if (draftBlocks("Apply or revert the macro draft before assigning keys")) return;
      const codes = activeCombo.keys.map(
        (_, i) => ui.view?.keycodes[`combo[${activeCombo.index}][${i}]`]?.code ?? 0,
      );
      const existing = codes.indexOf(cell.code);
      let keys = activeCombo.keys.filter(
        (_, i) => codes[i] !== 0 && codes[i] !== cell.code && codes.indexOf(codes[i]!) === i,
      );
      if (existing < 0) {
        if (keys.length >= 4) {
          notify("A combo supports at most four distinct trigger keycodes");
          return;
        }
        if (cell.code === 0) {
          notify("No key cannot be a combo trigger");
          return;
        }
        keys.push(cell.wire);
      }
      while (keys.length < 4) keys.push("KC_NO");
      void apply({ type: "setCombo", index: activeCombo.index, keys, output: activeCombo.output });
      return;
    }
    ui.cursor = id;
    ui.anchor = id;
    ui.inspectorPaths = [];
    ui.baseTarget = false;
    if (ui.swapMark) {
      if (draftBlocks()) return;
      const a = ui.swapMark;
      ui.swapMark = null;
      void apply({ type: "swapKeys", a, b: [{ layer: ui.layer, key: id }] });
      ui.selection = [id];
      return;
    }
    if (!toggle) {
      ui.selection = [id];
      return;
    }
    ui.selection = ui.selection.includes(id)
      ? ui.selection.filter((key) => key !== id)
      : [...ui.selection, id];
  }
  function editKey(id: string): void {
    if (ui.swapMark) { onkeyclick(id, false); return; }
    if (draftBlocks("Apply or revert the macro draft before assigning keys")) return;
    onkeyclick(id, false);
    ui.mode = "insert";
  }
  function menuKey(id: string, x: number, y: number): void {
    if (!ui.selection.includes(id)) onkeyclick(id, false);
    menu = { kind: "keys", x, y };
  }
  /** Board edits wait while a macro draft is open, as picker assignment and inspector edits do. */
  function draftBlocks(message = "Apply or revert the macro draft first"): boolean {
    if (!drafts) return false;
    notify(message);
    return true;
  }
  /** Enter on an active feature field: the keycode dialog then writes that field on submit. */
  function editField(path: string): void {
    if (draftBlocks("Apply or revert the macro draft before assigning keys")) return;
    ui.inspectorPaths = [path];
    ui.mode = "insert";
  }
  /** Delete on an active feature field writes KC_NO, as the picker's replaceFields assign does. */
  function clearField(path: string): void {
    if (draftBlocks("Apply or revert the macro draft before assigning keys")) return;
    void apply({ type: "replaceFields", paths: [path], keycode: "KC_NO" });
  }
  onMount(() => {
    const edit = ((event: CustomEvent<string>) => editField(event.detail)) as EventListener;
    const clear = ((event: CustomEvent<string>) => clearField(event.detail)) as EventListener;
    window.addEventListener("canvas-field-edit", edit);
    window.addEventListener("canvas-field-clear", clear);
    return () => {
      window.removeEventListener("canvas-field-edit", edit);
      window.removeEventListener("canvas-field-clear", clear);
    };
  });
  function assign(key: KeycodeView): void {
    if (draftBlocks("Apply or revert the macro draft before assigning keys")) return;
    if (ui.comboEditing !== null && activeFeaturePath[0] !== `combo[${ui.comboEditing}][4]`) {
      notify("Select this combo's output field before assigning from the picker");
      return;
    }
    if (!selectedPaths.length) {
      notify("Select a key or keycode field first");
      return;
    }
    if (ui.baseTarget) {
      void apply(
        { type: "patchFields", paths: selectedPaths, patch: { base: key.code } },
        "Base changed",
      );
      ui.baseTarget = false;
    } else void apply({ type: "replaceFields", paths: selectedPaths, keycode: key.wire });
  }
  function patch(patch: KeyPartsPatch): void {
    if (draftBlocks()) return;
    void apply({ type: "patchFields", paths: selectedPaths, patch });
  }
  async function open(discard = false): Promise<void> {
    busy = true;
    try {
      const view = await api.openDialog(discard);
      if (view) {
        resetDocument();
        setView(view);
        notify(`Opened ${view.path}`);
        void refreshGeometry();
      }
    } catch (e) {
      notify(errorText(e), true);
    } finally {
      busy = false;
    }
  }
  async function readKeyboard(device: DeviceDto): Promise<void> {
    if (busy || !picker) return;
    const { mode, discard } = picker;
    const name = device.product || "the keyboard";
    if (mode === "apply") {
      picker = null;
      applying = { path: device.path, name };
      return;
    }
    busy = true;
    try {
      if (mode === "open") {
        const view = await api.openDevice(device.path, discard);
        resetDocument();
        setView(view);
        notify(`Read ${name}. Nothing was written to it.`);
      } else {
        setView(await api.compareDevice(device.path));
        notify(`Compared with ${name}. Nothing was written to it.`);
      }
      picker = null;
    } catch (e) {
      if (picker) picker = { ...picker, error: errorText(e) };
    } finally {
      busy = false;
    }
  }
  /** Opens the write sheet for the keyboard at `path`, or at its new path after a replug. Otherwise asks which keyboard. */
  async function writeTo(path: string | null): Promise<void> {
    if (path === null) {
      picker = { mode: "apply", discard: false, error: "" };
      return;
    }
    busy = true;
    try {
      const device = findKeyboard(await api.listDevices(), path, ui.view?.uid ?? null);
      if (device) applying = { path: device.path, name: device.product || "the keyboard" };
      else picker = { mode: "apply", discard: false, error: "" };
    } catch (e) {
      picker = { mode: "apply", discard: false, error: errorText(e) };
    } finally {
      busy = false;
    }
  }
  /** After a write, read the keyboard again so the diff shows what it holds now. */
  async function afterApply(): Promise<void> {
    if (!applying) return;
    const { path, name } = applying;
    applying = null;
    busy = true;
    try {
      const device = findKeyboard(await api.listDevices(), path, ui.view?.uid ?? null);
      if (!device) {
        picker = { mode: "compare", discard: false, error: "" };
        return;
      }
      setView(await api.compareDevice(device.path));
      notify(`Read ${name} again after the write.`);
    } catch (e) {
      notify(`Could not read ${name} again: ${errorText(e)}`, true);
    } finally {
      busy = false;
    }
  }
  function beginSave(saveAs = false): void {
    if (drafts) {
      notify("Apply or revert the macro draft before saving");
      return;
    }
    if (!ui.view) return;
    review = { revision: ui.view.revision, saveAs, error: "", focusSave: true };
  }
  function openChanges(): void {
    if (!ui.view) return;
    review = { revision: ui.view.revision, saveAs: false, error: "", focusSave: false };
  }
  function jump(target: ChangeJump): void {
    review = null;
    afterSave = null;
    if (target.kind === "slot") {
      switchPanel(target.panel);
      ui.sideVisible = true;
      if (target.panel === "macros") ui.revealMacro = target.index;
      else ui.revealSlot = { panel: target.panel, index: target.index };
      return;
    }
    canvasPanel = false;
    selectLayer(target.layer);
    if (target.kind === "keys" && target.keyIds.length) {
      ui.selection = [...target.keyIds];
      ui.cursor = target.keyIds[0]!;
      ui.anchor = ui.cursor;
      ui.revealTick += 1;
      // After the sheet's focus scope returns focus to the toolbar, move it to the key.
      setTimeout(() => document.querySelector<SVGElement>(`.board [data-key-id="${ui.cursor}"]`)?.focus({ preventScroll: true }), 0);
    }
  }
  async function compareWith(base: DiffBase): Promise<void> {
    if (busy || !ui.view || ui.view.diffBase === base) return;
    busy = true;
    try {
      setView(await api.setDiffBase(base));
    } catch (e) {
      notify(base === "git" ? compareErrorText(errorText(e), fileName) : errorText(e), true);
    } finally {
      busy = false;
    }
  }
  async function confirmSave(): Promise<void> {
    if (busy || !review || !ui.view) return;
    if (review.revision < 0) {
      if ((await refresh()) && review && ui.view)
        review = {
          ...review,
          revision: ui.view.revision,
          error: "Review the current diff, then save again.",
        };
      return;
    }
    if (review.revision !== ui.view.revision) {
      notify("The document changed. Review its current diff before saving");
      review = {
        ...review,
        revision: ui.view.revision,
        error: "Review the current diff, then save again.",
      };
      return;
    }
    busy = true;
    let completed = false;
    try {
      const view = await (review.saveAs || !ui.view.path ? api.saveAsDialog() : api.save());
      if (view) {
        setView(view);
        review = null;
        completed = true;
        notify(`Saved ${view.path}`);
      }
    } catch (e) {
      const saveError = errorText(e);
      await refresh();
      notify(saveError, true);
      if (review) review = { ...review, revision: -1, error: saveError };
    } finally {
      busy = false;
    }
    if (completed && afterSave) {
      const action = afterSave;
      afterSave = null;
      if (action === "open") await open();
      else if (action === "openKeyboard") picker = { mode: "open", discard: false, error: "" };
      else if (action === "restart") await restartToUpdate(false);
      else await api.closeWindow();
    }
  }
  async function requestClose(): Promise<void> {
    if (busy) return;
    if (writing) {
      notify(WRITE_RUNNING_TEXT);
      return;
    }
    if (ui.view?.dirty || drafts) unsaved = "close";
    else {
      try {
        await api.closeWindow();
      } catch (e) {
        notify(errorText(e), true);
      }
    }
  }
  /** Commands that change the keymap or its layers. They wait while a macro draft is open. */
  const BOARD_EDITS = new Set([
    "editKey",
    "clearKeys",
    "transparentKeys",
    "cutKeys",
    "pasteKeys",
    "swapKeys",
    "clearLayer",
    "transparentLayer",
    "pasteLayer",
    "swapLayer",
    "moveLayer",
    "mirrorLeftToRight",
    "mirrorRightToLeft",
    "mirrorSwap",
  ]);
  async function command(id: string, arg: number | null = null): Promise<void> {
    menu = null;
    if (reason(id)) return;
    if (BOARD_EDITS.has(id) && draftBlocks()) return;
    if (id === "open") {
      if (drafts || ui.view?.dirty) unsaved = "open";
      else await open();
      return;
    }
    if (id === "openKeyboard") {
      if (drafts || ui.view?.dirty) unsaved = "openKeyboard";
      else picker = { mode: "open", discard: false, error: "" };
      return;
    }
    if (id === "compareKeyboard") {
      picker = { mode: "compare", discard: false, error: "" };
      return;
    }
    if (id === "cleanJournals") {
      cleaningJournals = true;
      return;
    }
    if (id === "writeKeyboard") {
      if (drafts) {
        notify("Apply or revert the macro draft before writing to the keyboard");
        return;
      }
      await writeTo(ui.view?.keyboard?.path ?? null);
      return;
    }
    if (id === "save" || id === "saveAs") {
      beginSave(id === "saveAs");
      return;
    }
    if (id === "checkUpdates") {
      void checkForUpdates({ manual: true });
      return;
    }
    if (id === "restartToUpdate") {
      await requestRestart();
      return;
    }
    if (id === "autoUpdatesOn" || id === "autoUpdatesOff") {
      setAutoChecks(id === "autoUpdatesOn");
      notify(id === "autoUpdatesOn" ? "Automatic update checks are on" : "Automatic update checks are off");
      return;
    }
    if (id === "panelKeymap") {
      showKeymap();
      return;
    }
    if (id === "themeSystem" || id === "themeLight" || id === "themeDark") {
      themeMode = id === "themeSystem" ? "system" : id === "themeLight" ? "light" : "dark";
      writeThemeMode(themeMode);
      return;
    }
    if (id === "viewKeyboard" || id === "viewMatrix") {
      setBoardView(id === "viewKeyboard" ? "keyboard" : "matrix");
      return;
    }
    if (id === "toggleInspector") {
      if (canvasPanel) showKeymap();
      setInspectorCollapsed(!inspectorCollapsed);
      return;
    }
    if (id === "goToLayer") {
      if (arg !== null && arg < (ui.view?.layerCount ?? 0)) {
        if (canvasPanel) showKeymap();
        selectLayer(arg);
      }
      return;
    }
    if (id === "findKeycode") {
      window.dispatchEvent(new Event("canvas-find-keycode"));
      return;
    }
    if (id === "shortcuts") {
      showingShortcuts = true;
      return;
    }
    if (id === "exportPng" && ui.view) {
      const view = ui.view;
      busy = true;
      notify("Rendering layer PNG…");
      try {
        const { png, layerCount } = await renderLayerSheet(view);
        const path = await api.exportLayers(png, view.revision);
        notify(
          path ? `Exported ${layerCount} ${layerCount === 1 ? "layer" : "layers"} to ${path}` : "PNG export canceled",
        );
      } catch (e) {
        notify(errorText(e), true);
      } finally {
        busy = false;
      }
      return;
    }
    if (id === "undo" || id === "redo") {
      if (draftBlocks()) return;
      await change(() => (id === "undo" ? api.undo() : api.redo()));
      ui.inspectorPaths = [];
      return;
    }
    if (id === "editKey") {
      ui.mode = "insert";
      return;
    }
    if (id === "swapKeys") {
      if (ui.selection.length !== 1) {
        notify("Select one key, then choose its swap target");
        return;
      }
      ui.swapMark = ui.selection.map((key) => ({ layer: ui.layer, key }));
      notify("Choose the key to swap with: arrows, then Space or Enter. Escape cancels.");
      return;
    }
    const keyOps = {
      clearKeys: "clearKeys",
      transparentKeys: "transparentKeys",
      copyKeys: "copyKeys",
      pasteKeys: "pasteKeys",
    } as const;
    if (id in keyOps) {
      await apply({ type: keyOps[id as keyof typeof keyOps], layer: ui.layer, keys: ui.selection });
      return;
    }
    if (id === "cutKeys") {
      if (await apply({ type: "copyKeys", layer: ui.layer, keys: ui.selection }))
        await apply({ type: "clearKeys", layer: ui.layer, keys: ui.selection });
      return;
    }
    if (id === "renameLayer") {
      rename = { kind: "layer", index: ui.layer, name: ui.view?.names.layers[ui.layer] ?? "" };
      return;
    }
    if (["copyLayer", "pasteLayer"].includes(id)) {
      await apply({ type: id as "copyLayer" | "pasteLayer", layer: ui.layer });
      return;
    }
    if (["clearLayer", "transparentLayer"].includes(id)) {
      await apply({ type: "clearLayer", layer: ui.layer, transparent: id === "transparentLayer" });
      return;
    }
    if (["swapLayer", "moveLayer"].includes(id)) {
      if (arg === null) {
        layerAction = id;
        return;
      }
      if (
        await apply(
          id === "swapLayer"
            ? { type: "swapLayers", a: ui.layer, b: arg }
            : { type: "moveLayer", from: ui.layer, to: arg },
        )
      )
        selectLayer(arg);
      layerAction = null;
      return;
    }
    if (id.startsWith("mirror")) {
      await apply({
        type: "mirrorLayer",
        layer: ui.layer,
        mode:
          id === "mirrorLeftToRight"
            ? "leftToRight"
            : id === "mirrorRightToLeft"
              ? "rightToLeft"
              : "swap",
      });
      return;
    }
    if (id === "diffDisk" || id === "diffGit" || id === "diffDevice") {
      await compareWith(id === "diffGit" ? "git" : id === "diffDevice" ? "device" : "disk");
      return;
    }
    if (id === "panelDiff") {
      openChanges();
      return;
    }
    const panels: Record<string, Panel> = {
      panelCombos: "combos",
      panelMacros: "macros",
      panelTapDances: "tapDances",
      panelKeyOverrides: "keyOverrides",
      panelAltRepeat: "altRepeat",
    };
    if (panels[id]) {
      switchPanel(panels[id]);
      ui.sideVisible = true;
      return;
    }
    if (id === "toggleComboOverlay") ui.showCombos = !ui.showCombos;
    if (id === "zoomIn" || id === "zoomOut" || id === "zoomFit") {
      if (!canvasPanel) setZoom(id === "zoomFit" ? "fit" : nextStep(boardScale, id === "zoomIn" ? 1 : -1));
      return;
    }
  }
  function modalOpen(): boolean {
    return Boolean(menu || layerAction || review || unsaved || rename || picker || applying || cleaningJournals || showingShortcuts)
      || ui.mode === "insert" || ui.mode === "palette"
      || document.querySelector('[aria-modal="true"]') !== null;
  }
  // The native menu exists on macOS inside Tauri only. It is built once and refreshed as the state it reads changes.
  const runsInTauri = "__TAURI_INTERNALS__" in window;
  let nativeMenu: { refresh: () => Promise<void> } | null = $state.raw(null);
  const WORKSPACE_IDS = new Set(["workspace1", "workspace2", "workspace3", "workspace4", "workspace5", "workspace6"]);
  const NEEDS_VIEW_IDS = new Set([...WORKSPACE_IDS, "nextRegion", "previousRegion", "goToLayer", "findKeycode"]);
  const THEME_MODES: Record<string, ThemeMode> = { themeSystem: "system", themeLight: "light", themeDark: "dark" };
  const menuHost: MenuHost = {
    blocked: () => modalOpen(),
    run(id) {
      if (id === "quit" || id === "closeWindow") void requestClose();
      else if (WORKSPACE_IDS.has(id)) showWorkspace(Number(id.slice(-1)));
      else if (id === "nextRegion") focusRegion(1);
      else if (id === "previousRegion") focusRegion(-1);
      // Without a layer number the palette's layer stage asks for one.
      else if (id === "palette" || id === "goToLayer") ui.mode = "palette";
      else if (id === "shortcuts") showingShortcuts = true;
      else void command(id);
    },
    enabled(id) {
      if (id === "palette") return true;
      if (NEEDS_VIEW_IDS.has(id)) return !!ui.view;
      return !reason(id);
    },
    checked(id) {
      if (id === "viewKeyboard") return boardView === "keyboard";
      if (id === "viewMatrix") return boardView === "matrix";
      return THEME_MODES[id] === themeMode;
    },
  };
  onMount(() => {
    if (!runsInTauri || !isMacPlatform(navigator.platform)) return;
    buildNativeMenu(menuHost)
      .then((built) => {
        nativeMenu = built;
      })
      .catch((error) => console.error("Could not build the native menu", error));
  });
  $effect(() => {
    void [ui.view, ui.view?.revision, ui.selection.length, boardView, themeMode, inspectorCollapsed, canvasPanel, busy, updater.readyVersion, updater.autoChecks, menu, layerAction, review, unsaved, rename, picker, applying, cleaningJournals, showingShortcuts, ui.mode];
    if (!nativeMenu) return;
    nativeMenu.refresh().catch((error) => console.error("Could not refresh the native menu", error));
  });
  function onkeydown(e: KeyboardEvent): void {
    if (canvasPanel && e.key.startsWith("Arrow")) return;
    if (e.key === "Escape" && (canvasBoardMenu)) { e.preventDefault();  canvasBoardMenu = false; return; }
    if (e.key === "Escape" && document.querySelector("[data-picker-open=true]")) return;
    if (e.key === "Escape" && dismissInteraction(false)) {
      e.preventDefault();
      return;
    }
    if (review && matchShortcut(e, ["save"], platformOf(navigator.platform)) === "save") {
      e.preventDefault();
      markHandled("save");
      void confirmSave();
      return;
    }
    if (modalOpen()) return;
    const p = platformOf(navigator.platform);
    // Find works from text fields too. Its default (the WebView find bar) is suppressed here.
    if (ui.view && matchShortcut(e, ["findKeycode"], p) === "findKeycode") {
      e.preventDefault();
      markHandled("findKeycode");
      void command("findKeycode");
      return;
    }
    // Works without a layout. The sheet's own handler closes it on the same key.
    if (matchShortcut(e, ["shortcuts"], p) === "shortcuts") {
      e.preventDefault();
      markHandled("shortcuts");
      showingShortcuts = true;
      return;
    }
    const regionKey = matchShortcut(
      e,
      ["nextRegion", "previousRegion", "workspace1", "workspace2", "workspace3", "workspace4", "workspace5", "workspace6"],
      p,
    );
    if (regionKey && ui.view) {
      e.preventDefault();
      markHandled(regionKey);
      if (regionKey === "nextRegion") focusRegion(1);
      else if (regionKey === "previousRegion") focusRegion(-1);
      else showWorkspace(Number(regionKey.slice(-1)));
      return;
    }
    if (
      !canvasPanel &&
      ui.view &&
      !e.defaultPrevented &&
      matchShortcut(e, ["renameLayer"], p) === "renameLayer" &&
      !(e.target instanceof Element && e.target.closest("input,textarea,select,[contenteditable]"))
    ) {
      // Also blocks the WebView reload that Ctrl+R would start.
      e.preventDefault();
      markHandled("renameLayer");
      void command("renameLayer");
      return;
    }
    if (
      !canvasPanel &&
      ui.view &&
      ui.mode === "normal" &&
      matchShortcut(e, ["selectAll"], p) === "selectAll" &&
      !(e.target instanceof Element && e.target.closest("input,textarea,select,[contenteditable]"))
    ) {
      e.preventDefault();
      markHandled("selectAll");
      const keys = boardView === "matrix" ? matrixKeys : ui.view.board?.keys ?? [];
      ui.selection = keys.map((key) => key.id);
      if (!ui.cursor) ui.anchor = keys[0]?.id ?? null;
      ui.inspectorPaths = [];
      return;
    }
    if (
      e.key === "Escape" &&
      ui.mode === "normal" &&
      !(e.target instanceof Element && e.target.closest("input,textarea,select,[contenteditable]"))
    ) {
      const here = regionOf(document.activeElement, regionElements(document, canvasPanel));
      if (here && here !== mainRegion(canvasPanel)) {
        e.preventDefault();
        focusMain();
        return;
      }
    }
    const target = e.target;
    if (target instanceof Element) {
      if (target.closest("[role=dialog],input,textarea,select,[contenteditable]")) return;
      // Roving groups (layer tabs, workspace tabs, toolbar) use these keys for their own focus moves.
      if (
        target.closest("[data-roving]") &&
        ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)
      )
        return;
      const control = target.closest("button,summary,a[href],[role=button],[role=menuitem]");
      // Arrows always reach the board: a focused toolbar button (a zoom button, say) must not swallow them.
      if (
        control &&
        !target.closest("[data-key-id]") &&
        !e.key.startsWith("Arrow") &&
        !matchShortcut(e, ["open", "openKeyboard", "save", "saveAs", "undo", "redo", "palette", "zoomIn", "zoomOut", "zoomFit"], p)
      )
        return;
    }
    if (ui.mode !== "normal") return;
    const action = actionFor(ui.mode, e, navigator.platform);
    if (!action) return;
    e.preventDefault();
    if (action.kind === "zoomIn" || action.kind === "zoomOut" || action.kind === "zoomFit") {
      markHandled(action.kind);
      if (!canvasPanel) setZoom(action.kind === "zoomFit" ? "fit" : nextStep(boardScale, action.kind === "zoomIn" ? 1 : -1));
      return;
    }
    if (action.kind === "move") {
      const previous = ui.cursor;
      const keys = boardView === "matrix" ? matrixKeys : ui.view?.board?.keys ?? [];
      ui.cursor = previous ? neighbor(keys, previous, action.dir) : keys[0]?.id ?? "";
      ui.revealTick += 1;
      if (action.extend && ui.cursor) {
        // Shift+arrow keeps the anchor and selects the range it spans with the cursor.
        const anchor = ui.anchor ?? (previous || ui.cursor);
        ui.anchor = anchor;
        ui.selection = boardView === "matrix" ? matrixRange(keys, anchor, ui.cursor) : keyboardRange(keys, anchor, ui.cursor);
      } else {
        ui.anchor = ui.cursor || null;
        ui.selection = [ui.cursor].filter(Boolean);
      }
      ui.inspectorPaths = [];
      return;
    }
    if (action.kind === "layer") {
      if (canvasPanel) return;
      if (action.layer < (ui.view?.layerCount ?? 0)) selectLayer(action.layer);
      return;
    }
    if (action.kind === "palette") {
      markHandled("palette");
      ui.mode = "palette";
      return;
    }
    if (action.kind === "escape") {
      dismissInteraction(true);
      return;
    }
    const map: Partial<Record<Action["kind"], string>> = {
      open: "open",
      openKeyboard: "openKeyboard",
      save: "save",
      saveAs: "saveAs",
      undo: "undo",
      redo: "redo",
      insert: "editKey",
      copy: "copyKeys",
      paste: "pasteKeys",
      cut: "cutKeys",
      clear: "clearKeys",
    };
    const id = map[action.kind];
    if (id) {
      markHandled(id);
      void command(id);
    }
  }
  function dismissInteraction(clearSelection: boolean): boolean {
    const hadTransient = !!(
      picker ||
      menu ||
      layerAction ||
      review ||
      unsaved ||
      rename ||
      ui.mode === "insert" ||
      ui.mode === "palette"
    );
    menu = null;
    layerAction = null;
    picker = null;
    if (review) {
      review = null;
      afterSave = null;
    }
    unsaved = null;
    rename = null;
    if (ui.mode === "insert" || ui.mode === "palette") ui.mode = "normal";
    if (!hadTransient && clearSelection) {
      ui.cursor = "";
      ui.anchor = null;
      ui.selection = [];
      ui.inspectorPaths = [];
      ui.swapMark = null;
      ui.baseTarget = false;
      finishTriggers();
    }
    return hadTransient;
  }
  function saveTapDance(td: TapDanceDto): void {
    void apply({ type: "setTapDance", ...td });
  }
  function saveOverride(ko: KeyOverrideDto): void {
    void apply({ type: "setKeyOverride", ...ko });
  }
  function saveAltRepeat(ar: AltRepeatDto): void {
    void apply({ type: "setAltRepeat", ...ar });
  }
  function saveMacro(index: number, actions: MacroActionDto[]): Promise<boolean> {
    return apply({ type: "setMacro", index, actions });
  }
  onMount(() => {
    let unlisten: (() => void) | undefined;
    void (async () => {
      await refresh();
      await tick();
      await api.smokeReport(
        document.querySelectorAll("[data-key-id]").length,
        ui.view?.layerCount ?? 0,
        ui.view?.board?.name ?? "none",
      );
      unlisten = await listen("request-close", () => void requestClose());
      if (ui.view) void refreshGeometry();
    })();
    setFocusFallback(() => {
      const target =
        document.querySelector<HTMLElement>('.board [data-key-id][tabindex="0"]') ??
        document.querySelector<HTMLElement>(".slot-cell.active");
      target?.focus();
    });
    return () => {
      setFocusFallback(null);
      unlisten?.();
    };
  });
</script>

<svelte:window
  {onkeydown}
  onpointermove={(e) => {
    if (blankPress?.pointer === e.pointerId)
      blankPress.moved ||= Math.hypot(e.clientX - blankPress.x, e.clientY - blankPress.y) > 6;
  }}
  onpointerup={(e) => {
    if (blankPress?.pointer === e.pointerId) blankPress = null;
  }}
  onpointercancel={(e) => {
    if (blankPress?.pointer === e.pointerId) blankPress = null;
  }}
  onclick={(e) => {
    if (e.target instanceof Element && !e.target.closest(".popover-anchor")) {  canvasBoardMenu = false; }
    if (menu && e.target instanceof Element && !e.target.closest(".menu")) menu = null;
  }}
  bind:innerWidth={viewportWidth}
  bind:innerHeight={viewportHeight}
/>
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="app canvas-app"
  aria-busy={busy}
  inert={busy}
  onpointerdown={(e) => {
    blankPress =
      e.button === 0 && blankTarget(e)
        ? { pointer: e.pointerId, x: e.clientX, y: e.clientY, moved: false }
        : null;
  }}
  onpointerup={(e) => {
    const press = blankPress;
    if (press?.pointer !== e.pointerId) return;
    blankPress = null;
    if (!press.moved && Math.hypot(e.clientX - press.x, e.clientY - press.y) <= 6 && blankTarget(e))
      dismissInteraction(true);
  }}
>
  <header class="toolbar canvas-toolbar" data-region="toolbar" role="toolbar" aria-label="Document" use:roving={{ selector: "button", orientation: "horizontal", wrap: true }}>
    <strong class="brand">vile<span class="brand-dot">.</span></strong>
    <div class="document-title" title={keyboardTitle}><Icon name="file"/><span>{ui.view?.path?.split(/[\\/]/).pop() || (ui.view?.keyboard ? keyboardName : 'No layout open')}</span><span class="document-type">{ui.view && !ui.view.path && ui.view.keyboard ? 'Read from keyboard' : 'Vial layout'}</span></div>
    <div class="history-actions">
      <button class="icon-button" aria-label="Undo" title={`Undo · ${formatShortcut("undo", navigator.platform)}`} disabled={!!reason('undo')} onclick={() => void command('undo')}><Icon name="undo"/></button>
      <button class="icon-button" aria-label="Redo" title={`Redo · ${formatShortcut("redo", navigator.platform)}`} disabled={!!reason('redo')} onclick={() => void command('redo')}><Icon name="redo"/></button>
    </div>
    {#if drafts}<button class="draft-indicator" onclick={() => { switchPanel('macros'); ui.sideVisible = true; ui.revealMacro = ui.draftMacro; }}>Macro draft M{ui.draftMacro}</button>{/if}
    <span class="spacer"></span>
    <button class="command-button" onclick={() => (ui.mode = 'palette')}><Icon name="command"/>Commands<kbd>{formatShortcut("palette", navigator.platform)}</kbd></button>
    <nav class="board-view-switch" aria-label="Board view">
      <button class:active={boardView === "keyboard"} aria-pressed={boardView === "keyboard"} title="Physical layout from the definition" onclick={() => setBoardView("keyboard")}>Keyboard</button>
      <button class:active={boardView === "matrix"} aria-pressed={boardView === "matrix"} title="Electrical rows and columns, as stored in the .vil file" onclick={() => setBoardView("matrix")}>Matrix</button>
    </nav>
    <button class="icon-button theme-button" aria-label={themeLabel} title={themeLabel} onclick={cycleTheme}><Icon name={themeIcon}/></button>
    <button class="pending-button" title={countTitle} aria-label={countText} onclick={openChanges}><span class:has-changes={ui.view?.dirty} class="status-dot"></span><span class="count-wide">{countText}</span><span class="count-narrow" aria-hidden="true">{total}</span></button>
    <button class="save-button" title={reason('save') || `Review the changes, then save · ${formatShortcut("save", navigator.platform)}`} disabled={!!reason('save')} onclick={() => void command('save')}><span class="save-wide">Review &amp; save</span><span class="save-narrow">Save</span><kbd>{formatShortcut("save", navigator.platform)}</kbd></button>
  </header>
  {#if ui.view && ui.view.board}
    <div class="canvas-context">
      <div class="context-actions">
        <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
        <nav
          class="workspace-switcher"
          role="tablist"
          aria-label="Workspace panels"
          data-region="workspaces"
          bind:this={workspaceSwitcher}
          use:roving={{
            selector: '[role="tab"]',
            orientation: "horizontal",
            wrap: false,
            current: () => workspaceSwitcher?.querySelector('[aria-selected="true"]') ?? null,
            activate: (item) => item.click(),
          }}
        >
          <button role="tab" data-workspace-index="1" class:active={!canvasPanel} aria-selected={!canvasPanel} onclick={showKeymap}>Keymap</button>
          {#each PANELS as panel, i}<button role="tab" data-workspace-index={i + 2} class:active={canvasPanel && ui.panel === panel} aria-selected={canvasPanel && ui.panel === panel} onclick={() => openPanel(panel as Panel)}>{canvasPanelNames[panel]}</button>{/each}
        </nav>
      </div>
    </div>
    <div
      class="workspace" class:feature-workspace={canvasPanel} data-workspace={canvasPanel ? ui.panel : "keymap"}
      bind:this={workspaceEl}
    >
      <main class="board" class:hidden={canvasPanel} data-region="board">
        <div class="board-heading"><div><span class="canvas-eyebrow">Layer {ui.layer}</span><div class="layer-title"><h2>{ui.view.names.layers[ui.layer] || 'Layer ' + ui.layer}</h2><button class="icon-button layer-rename" aria-label="Rename layer" title="Rename layer" onclick={() => (rename = { kind: "layer", index: ui.layer, name: ui.view?.names.layers[ui.layer] ?? "" })}><Icon name="pencil" size={14} /></button></div></div><div class="canvas-layer-switcher">      <LayerBar
      layerCount={ui.view.layerCount}
      current={ui.layer}
      diff={ui.view.diff}
      names={ui.view.names}
      onselect={selectLayer}
      onmenu={(layer, x, y) => {
        selectLayer(layer);
        menu = { kind: "layer", x, y };
      }}
      onrename={(layer) => {
        selectLayer(layer);
        rename = { kind: "layer", index: layer, name: ui.view?.names.layers[layer] ?? "" };
      }}
    />
</div></div>
        {#if ui.comboEditing !== null}<p class="notice">
            Editing combo {ui.comboEditing} triggers. Click board keys to toggle their keycodes.
            <button onclick={finishTriggers}>Done</button>
          </p>{/if}
        <div class="keyboard-viewport">
          <Keyboard
            keys={boardView === "matrix" ? matrixKeys : ui.view.board.keys}
            matrix={boardView === "matrix"}
            empties={boardView === "matrix" ? matrixEmpties : []}
            fit={{ maxWidth: 1040, maxHeight: compact ? 360 : 455 }}
            zoom={boardZoom}
            onzoom={setZoom}
            bind:scale={boardScale}
            occluders={boardOccluders}
            revealTick={ui.revealTick}
            baseline={ui.view.baseline.keycodes}
            {cells}
            cursor={ui.cursor}
            selection={comboSelection}
            {onkeyclick}
            locked={ui.comboEditing !== null || busy}
            onmarquee={(ids, additive, end) => {
              ui.selection = additive ? Array.from(new Set([...ui.selection, ...ids])) : ids;
              // The key the marquee ended nearest becomes both cursor and anchor.
              if (end) ui.cursor = end;
              ui.anchor = end;
              ui.inspectorPaths = [];
            }}
            onblankclick={() => dismissInteraction(true)}
            ondragkey={(from, to, copy) => {
              if (draftBlocks()) return;
              if (copy) {
                const source = cells.find((cell) => cell.id === from);
                if (source)
                  void apply({ type: "setKeys", layer: ui.layer, keys: [to], keycode: source.wire });
              } else
                void apply({
                  type: "swapKeys",
                  a: [{ layer: ui.layer, key: from }],
                  b: [{ layer: ui.layer, key: to }],
                });
            }}
            onassign={(id, wire) => {
              if (draftBlocks("Apply or revert the macro draft before assigning keys")) return;
              void apply({ type: "setKeys", layer: ui.layer, keys: [id], keycode: wire });
            }}
            onedit={editKey}
            onmenu={menuKey}
            overlays={ui.showCombos && boardView === "keyboard" ? comboOverlays(ui.view.combos, cells, ui.view.board.keys) : []}
            detailOf={(code) => slotDetail(ui.view, code)}
          />
        </div>
        <div class="board-caption">
          <span title={legendTitle}><i class="legend-dot"></i>{device ? "Differs from keyboard" : git ? "Changed since commit" : "Changed since save"}</span>
          <span class="board-hints">{`Shift- or ${isMacPlatform(navigator.platform) ? "⌘" : "Ctrl"}-click to add or remove`} <span class="hint-separator">·</span> Double-click to type a keycode</span>
          <div class="zoom-controls" role="group" aria-label="Zoom">
            <button class="icon-button" aria-label="Zoom out" title={`Zoom out · ${formatShortcut("zoomOut", navigator.platform)}`} disabled={boardScale <= 0.25 + 0.001} onclick={() => setZoom(nextStep(boardScale, -1))}><Icon name="minus" size={14} /></button>
            <button class="zoom-level" aria-pressed={boardZoom === "fit"} aria-label={`Zoom ${Math.round(boardScale * 100)}%. Fit to window`} title={`Fit to window · ${formatShortcut("zoomFit", navigator.platform)}`} onclick={() => setZoom("fit")}>{boardZoom === "fit" ? "Fit" : `${Math.round(boardScale * 100)}%`}</button>
            <button class="icon-button" aria-label="Zoom in" title={`Zoom in · ${formatShortcut("zoomIn", navigator.platform)}`} disabled={boardScale >= 4 - 0.001} onclick={() => setZoom(nextStep(boardScale, 1))}><Icon name="plus" size={14} /></button>
          </div>
        </div>
        {#if visibleEncoderPaths.length}<details
            ontoggle={(e) => {
              if (
                !e.currentTarget.open &&
                ui.inspectorPaths[0]?.startsWith(`encoder_layout[${ui.layer}]`)
              )
                ui.inspectorPaths = [];
            }}
          >
            <summary>Knobs{#if visibleEncoderPaths.some((p) => ui.view?.baseline.keycodes[p])}<i class="change-dot" aria-hidden="true"></i>{/if}</summary
            >{#if !Array.isArray(ui.view.board.encoderIndices)}<p class="hint">
                The keyboard definition is unavailable, so these encoder bindings are not confirmed as installed knobs.
              </p>{/if}{#each visibleEncoderPaths as path}<Field plain
                {path}
                label={encoderLabel(path)}
              />{/each}
          </details>{/if}
      </main>
      <div class="floating-picker-host" class:hidden={canvasPanel && !activeFeaturePath.length} data-region="picker"><Picker view={ui.view} onchoose={assign} choosingBase={ui.baseTarget} target={targetLabel} /></div>
      {#if !canvasPanel && !inspectorCollapsed}<div class="inspector-edge" style:right={`${sideWidth + 16 - 4}px`}><ResizeHandle
            orientation="vertical"
            label="Resize editor panel"
            value={sideWidth}
            min={240}
            max={sideMax}
            initial={INSPECTOR_WIDTH}
            onresize={(value) => (panelSizes.side = value)}
          /></div>{/if}
      <aside
        bind:this={asideEl}
        data-region="inspector"
        class:hidden={!ui.sideVisible}
        class:floating-card={!canvasPanel}
        class:collapsed={!canvasPanel && inspectorCollapsed}
        class:feature-editor={canvasPanel}
        class:has-feature-inspection={activeFeaturePath.length > 0}
        style:--inspector-w={`${sideWidth}px`}
        style:top={!canvasPanel && inspectorCollapsed && pillTop !== null ? `${pillTop}px` : null}
      >
        <div class="inspector-heading">{#if canvasPanel}<h1>{canvasPanelNames[ui.panel]}</h1>{#if canvasLedes[ui.panel]}<p class="feature-lede">{canvasLedes[ui.panel]}</p>{/if}{:else}<span class="canvas-eyebrow">Key inspector</span>{#if inspectorCollapsed && ui.selection.length}<span class="hint">{ui.selection.length} selected</span>{/if}{/if}{#if !canvasPanel}<button class="icon-button inspector-toggle" aria-expanded={!inspectorCollapsed} aria-label={inspectorCollapsed ? "Show inspector" : "Hide inspector"} title={inspectorCollapsed ? "Show inspector" : "Hide inspector"} onclick={() => setInspectorCollapsed(!inspectorCollapsed)}><Icon name="chevron" size={14} /></button>{/if}</div>
        <div class="canvas-selection-inspector" class:hidden={canvasPanel && !activeFeaturePath.length}>
        {#if inspected.length}<Inspector
            keys={inspected}
            layerCount={ui.view.layerCount}
            onpatch={patch}
            onbase={() => { ui.baseTarget = !ui.baseTarget; if (ui.baseTarget) window.dispatchEvent(new Event("canvas-find-key")); }}
            choosing={ui.baseTarget}
          />{:else}<p class="hint">
            Select a key on the board to edit its tap action, modifiers and hold behavior.
          </p>{/if}
        </div>
        <div class="canvas-feature-editor" class:hidden={!canvasPanel}>
        <div class:hidden={ui.panel !== "combos"}>
          <ComboEditor
            combos={ui.view.combos}
            onoperation={apply}
            onrename={(index) =>
              (rename = { kind: "combo", index, name: ui.view?.names.combos[index] ?? "" })}
          />
        </div>
        <div class:hidden={ui.panel !== "macros"}>
          {#key ui.generation}<MacroEditor macros={ui.view.macros} onsave={saveMacro} onoperation={apply} />{/key}
        </div>
        <div class:hidden={ui.panel !== "tapDances"}>
          <TapDanceEditor tapDances={ui.view.tapDances} onsave={saveTapDance} onoperation={apply} />
        </div>
        <div class:hidden={ui.panel !== "keyOverrides"}>
          <KeyOverrideEditor
            keyOverrides={ui.view.keyOverrides}
            layerCount={ui.view.layerCount}
            onsave={saveOverride}
            onoperation={apply}
          />
        </div>
        <div class:hidden={ui.panel !== "altRepeat"}>
          <AltRepeatEditor altRepeatKeys={ui.view.altRepeatKeys} onsave={saveAltRepeat} onoperation={apply} />
        </div>
        </div>
      </aside>
    </div>
  {:else}<main class="empty">
      <h1>Edit your keyboard visually.</h1>
      <div class="empty-actions">
        <button onclick={() => void command("open")}>Open a Vial layout <kbd>{formatShortcut("open", navigator.platform)}</kbd></button>
        <button onclick={() => void command("openKeyboard")}>Read a keyboard <kbd>{formatShortcut("openKeyboard", navigator.platform)}</kbd></button>
      </div>
    </main>{/if}
  {#if ui.mode === "insert"}<div class="overlay">
      <div
        class="dialog"
        role="dialog"
        aria-modal="true"
        aria-label="Type keycode"
        tabindex="-1"
        use:focusScope={() => (ui.mode = "normal")}
      >
        <h2>Type a keycode</h2>
        <KeycodeInput
          initial={inspected.length === 1 ? inspected[0]!.wire : ""}
          onsubmit={(wire) => {
            ui.mode = "normal";
            if (selectedPaths.length && !draftBlocks("Apply or revert the macro draft before assigning keys"))
              void apply({ type: "replaceFields", paths: selectedPaths, keycode: wire });
          }}
          oncancel={() => (ui.mode = "normal")}
        /><button onclick={() => (ui.mode = "normal")}>Cancel <kbd>Esc</kbd></button>
      </div>
    </div>{/if}
  <div class="toast" class:shown={toastVisible || busyShown} role="status" aria-live="polite" inert={!(toastVisible || busyShown)}>
    <span title={busy ? undefined : ui.messageDetail || undefined}>{busy ? "Working…" : ui.message}</span>{#if ui.messageAction}<button class="toast-action" onclick={runToastAction}>{ui.messageAction.label}</button>{/if}{#if ui.messageError || ui.messageSticky}<button class="toast-dismiss" aria-label="Dismiss message" onclick={() => (toastVisible = false)}>Dismiss</button>{/if}
  </div>
  {#if ui.view?.warnings.length}<div class="warnings" role="status">
      {ui.view.warnings.join(" · ")}
    </div>{/if}
  <DragPreview />
</div>
{#if menu}<div
    class="menu"
    use:focusScope={() => (menu = null)}
    use:roving={{ selector: '[role="menuitem"]', orientation: "vertical", wrap: true }}
    tabindex="-1"
    style:left={`${Math.max(8, Math.min(menu.x, viewportWidth - 270))}px`}
    style:top={`${Math.max(8, Math.min(menu.y, viewportHeight - 380))}px`}
    role="menu"
  >
    {#each menuCommands as c}<button
        role="menuitem"
        disabled={!!reason(c.id)}
        title={reason(c.id)}
        onclick={() => void command(c.id)}
         data-menu-divider={["copyKeys", "swapKeys", "clearLayer", "copyLayer", "mirrorLeftToRight"].includes(c.id)}><span class="menu-label">{canvasMenuLabels[c.id] || c.title}</span>{#if reason(c.id)}<small class="menu-reason">{reason(c.id)}</small>{/if}<kbd>{c.shortcut}</kbd></button
      >{/each}<button role="menuitem" onclick={() => (menu = null)}>Cancel <kbd>Esc</kbd></button>
  </div>{/if}
{#if layerAction}<div class="overlay">
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Choose layer"
      tabindex="-1"
      use:focusScope={() => (layerAction = null)}
    >
      <h2>{layerAction === "swapLayer" ? "Swap with layer" : "Move to layer"}</h2>
      <div class="row">
        {#each Array.from({ length: ui.view?.layerCount ?? 0 }, (_, i) => i) as i}<button
            onclick={() => void command(layerAction!, i)}
            >{layerTabName(ui.view?.names, i)}</button
          >{/each}
      </div>
      <button onclick={() => (layerAction = null)}>Cancel</button>
    </div>
  </div>{/if}
{#if review && ui.view}<ChangesSheet view={ui.view} {groups} {total} {review} {busy} {drafts}
    oncompare={(base) => void compareWith(base)} onjump={jump} onsave={() => void confirmSave()}
    onsaveas={() => { if (review) review = { ...review, saveAs: true }; }}
    onwrite={() => { review = null; afterSave = null; void command("writeKeyboard"); }}
    oncancel={() => { review = null; afterSave = null; }} />{/if}
{#if cleaningJournals}<JournalsSheet oncancel={() => (cleaningJournals = false)} />{/if}
{#if showingShortcuts}<ShortcutsSheet oncancel={() => (showingShortcuts = false)} />{/if}
{#if applying}<ApplySheet
    path={applying.path}
    keyboardName={applying.name}
    oncancel={() => (applying = null)}
    onpick={() => {
      applying = null;
      picker = { mode: "apply", discard: false, error: "" };
    }}
    onwriting={(active) => (writing = active)}
    ondone={() => void afterApply()}
    onretry={() => {
      const path = applying?.path ?? null;
      applying = null;
      void writeTo(path);
    }}
  />{/if}
{#if picker}<KeyboardPicker
    mode={picker.mode}
    uid={picker.mode !== "open" ? ui.view?.uid : null}
    {busy}
    error={picker.error}
    onpick={(device) => void readKeyboard(device)}
    oncancel={() => (picker = null)}
  />{/if}
{#if unsaved}<div class="overlay">
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Unsaved changes"
      tabindex="-1"
      use:focusScope={() => (unsaved = null)}
    >
      <h2>Keep the pending changes?</h2>
      <p>
        {drafts
          ? "A macro draft also needs to be applied or reverted before saving."
          : "The current layout has unsaved changes."}
      </p>
      <div class="row">
        <button
          disabled={drafts}
          onclick={() => {
            afterSave = unsaved;
            unsaved = null;
            beginSave();
          }}>Review and save</button
        ><button
          onclick={() => {
            const action = unsaved;
            unsaved = null;
            if (action === "open") void open(true);
            else if (action === "openKeyboard") picker = { mode: "open", discard: true, error: "" };
            else if (action === "restart") void restartToUpdate(true);
            else void api.closeWindow();
          }}>Discard and {unsaved === "open" || unsaved === "openKeyboard" ? "open" : unsaved === "restart" ? "restart" : "close"}</button
        ><button onclick={() => (unsaved = null)}>Cancel</button>
      </div>
    </div>
  </div>{/if}
{#if rename}<div
    class="overlay"
    role="presentation"
    onpointerdown={(e) => (renamePress = e.target === e.currentTarget)}
    onclick={(e) => {
      if (renamePress && e.target === e.currentTarget) rename = null;
    }}
  >
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      tabindex="-1"
      use:focusScope={() => (rename = null)}
      aria-label="Name item"
      onkeydown={(e) => {
        // The shortcut that opened a layer rename closes it.
        if (rename?.kind === "layer" && matchShortcut(e, ["renameLayer"], platformOf(navigator.platform))) {
          e.preventDefault();
          e.stopPropagation();
          markHandled("renameLayer");
          rename = null;
        }
      }}
    >
      <form
        class="rename-form"
        onsubmit={(e) => {
          e.preventDefault();
          if (rename)
            void apply({ type: "rename", ...rename }).then((ok) => {
              if (ok) rename = null;
            });
        }}
      >
        <h2>Name {rename.kind} {rename.index}</h2>
        <input aria-label="Name" maxlength="100" bind:value={rename.name} />
        <div class="row">
          <button type="submit">Apply</button><button type="button" onclick={() => (rename = null)}
            >Cancel</button
          >
        </div>
      </form>
    </div>
  </div>{/if}
{#if ui.mode === "palette"}<Palette
    layerCount={ui.view?.layerCount ?? 0}
    onrun={(id, arg) => {
      ui.mode = "normal";
      void command(id, arg);
    }}
    onclose={() => (ui.mode = "normal")}
  />{/if}

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    overflow: hidden;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
    padding: 10px 16px;
    border-bottom: 1px solid var(--key-border);
  }
  .brand {
    font-size: 22px;
    margin-right: 16px;
    letter-spacing: -1px;
  }
  .spacer {
    flex: 1;
  }
  .workspace {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .inspector-edge {
    position: absolute;
    top: var(--space-4);
    bottom: calc(var(--space-4) + 40px);
    width: 8px;
    z-index: 6;
  }
  .board {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    padding: 16px;
    overflow: auto;
  }
  .keyboard-viewport {
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: auto;
  }
  .board-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 16px;
    color: var(--muted);
    font-size: 12px;
  }
  aside {
    padding: 16px;
    overflow: auto;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-bottom: 8px;
  }
  .active {
    background: var(--selected);
  }
  .hint {
    color: var(--muted);
    font-size: 13px;
  }
  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
  }
  .empty h1 {
    font-size: 24px;
    font-weight: 500;
  }
  .empty-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2, 8px);
  }
  .warnings {
    padding: 6px 16px;
    color: var(--changed);
    font-size: 12px;
  }
  .overlay {
    position: fixed;
    inset: 0;
    background: #0005;
    display: grid;
    place-items: center;
    z-index: 20;
  }
  .dialog {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: min(320px, calc(100vw - 24px));
    max-width: calc(100vw - 24px);
    max-height: 80vh;
    overflow: auto;
    background: var(--bg);
    padding: 24px;
    border: 1px solid var(--key-border);
    border-radius: 12px;
    box-shadow: 0 16px 60px #0004;
  }
  .dialog h2 {
    font-size: 18px;
    margin: 0;
  }
  .menu {
    position: fixed;
    z-index: 10;
    display: flex;
    flex-direction: column;
    width: min(260px, calc(100vw - 16px));
    max-height: min(380px, calc(100vh - 16px));
    overflow-y: auto;
    background: var(--bg);
    padding: 6px;
    border: 1px solid var(--key-border);
    border-radius: 8px;
    box-shadow: 0 8px 24px #0003;
  }
  .menu button {
    display: flex;
    justify-content: space-between;
    text-align: left;
    border: 0;
  }
  .hidden {
    display: none;
  }
  .notice {
    font-size: 13px;
    color: var(--cursor);
  }
  .rename-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  @media (max-width: 900px) {
    .toolbar {
      padding: 6px 8px;
    }
    .brand {
      margin-right: 4px;
    }
    .board {
      padding: 8px;
    }
    .board-heading {
      margin-bottom: 8px;
    }
  }
</style>
