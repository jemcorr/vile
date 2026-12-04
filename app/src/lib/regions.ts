/** Pure DOM helpers for moving keyboard focus between the window's regions. No Svelte here. */

export type RegionId =
  | "toolbar"
  | "workspaces"
  | "ribbon"
  | "board"
  | "slots"
  | "editor"
  | "inspector"
  | "picker"
  | "toast";

/** Board keys are SVG groups, so a focus target can be either kind of element. */
export type Focusable = HTMLElement | SVGElement;

export interface Region {
  id: RegionId;
  el: HTMLElement;
}

const FOCUSABLE =
  'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), summary, [tabindex]:not([tabindex="-1"])';

/** False when the element or an ancestor is hidden, hidden by attribute, or inert. */
export function isVisible(el: Element): boolean {
  return !el.closest(".hidden,[hidden],[inert]");
}

function firstVisible(nodes: NodeListOf<HTMLElement>): HTMLElement | null {
  for (const node of nodes) if (isVisible(node)) return node;
  return null;
}

/** The visible regions in their fixed order. Keymap and feature workspaces differ. */
export function regionElements(root: ParentNode, feature: boolean): Region[] {
  const out: Region[] = [];
  const add = (id: RegionId, el: Element | null): void => {
    if (el instanceof HTMLElement && isVisible(el)) out.push({ id, el });
  };
  add("toolbar", root.querySelector("header.toolbar"));
  add("workspaces", root.querySelector("nav.workspace-switcher"));
  if (!feature) add("ribbon", root.querySelector(".canvas-layer-switcher"));
  if (!feature) add("board", root.querySelector("main.board"));
  if (feature) add("slots", firstVisible(root.querySelectorAll(".canvas-feature-editor .feature-slot-list")));
  if (feature) add("editor", firstVisible(root.querySelectorAll(".canvas-feature-editor .slot-form")));
  add(
    "inspector",
    feature ? root.querySelector("aside .canvas-selection-inspector") : root.querySelector("aside"),
  );
  add("picker", root.querySelector(".floating-picker-host"));
  const toast = root.querySelector(".toast");
  if (toast instanceof HTMLElement && toast.classList.contains("shown") && toast.querySelector("button") && isVisible(toast)) {
    out.push({ id: "toast", el: toast });
  }
  return out;
}

/** The most specific region containing the node: the one nested inside all other matches. */
export function regionOf(node: Element | null, regions: Region[]): RegionId | null {
  if (!node) return null;
  let best: Region | null = null;
  for (const region of regions) {
    if (!region.el.contains(node)) continue;
    if (!best || best.el.contains(region.el)) best = region;
  }
  return best?.id ?? null;
}

function usable(el: Element | null | undefined, within: HTMLElement): el is Focusable {
  return (
    el instanceof Element &&
    el.isConnected &&
    within.contains(el) &&
    isVisible(el) &&
    !el.matches(":disabled")
  );
}

/** The element that receives focus when the region is entered, or null when it has none. */
export function entryPoint(id: RegionId, el: HTMLElement, remembered: Focusable | undefined): Focusable | null {
  if (usable(remembered, el)) return remembered;
  let specific: Element | null = null;
  switch (id) {
    case "board":
      specific = el.querySelector('[data-key-id][tabindex="0"]');
      break;
    case "slots":
      specific = el.querySelector(".slot-cell.active") ?? el.querySelector(".slot-cell");
      break;
    case "ribbon":
      specific = el.querySelector('[aria-current="true"]') ?? el.querySelector("button");
      break;
    case "inspector":
      if (el.classList.contains("collapsed")) specific = el.querySelector(".inspector-toggle");
      break;
  }
  if (usable(specific, el)) return specific;
  for (const candidate of el.querySelectorAll<HTMLElement>(FOCUSABLE)) {
    if (usable(candidate, el)) return candidate;
  }
  return null;
}

export function mainRegion(feature: boolean): RegionId {
  return feature ? "slots" : "board";
}

/** The next or previous region, wrapping at both ends. A missing current region starts at the first or last. */
export function cycle(regions: Region[], current: RegionId | null, step: 1 | -1): Region | null {
  if (regions.length === 0) return null;
  const index = current === null ? -1 : regions.findIndex((region) => region.id === current);
  if (index === -1) return step === 1 ? regions[0]! : regions[regions.length - 1]!;
  return regions[(index + step + regions.length) % regions.length]!;
}
