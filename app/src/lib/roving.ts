/**
 * A roving tab stop for a group of widgets (tabs, toolbars, grids). Exactly one item takes
 * tabindex 0; arrow, Home and End keys move focus between items. Pure DOM, no Svelte here.
 */

export interface RovingOptions {
  /** Items, matched with `node.querySelectorAll`. */
  selector: string;
  orientation: "horizontal" | "vertical" | "grid";
  /** Wrap around at either end. Default true. */
  wrap?: boolean;
  /** The item that should hold the tab stop. Defaults to the last focused item, then the first enabled item. */
  current?: () => Element | null;
  /** Called after arrows or Home/End move focus. Lets a tablist select on focus. */
  activate?: (item: HTMLElement) => void;
}

const NAV_KEYS = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"]);

function isDisabled(el: Element): boolean {
  return el.matches(":disabled") || el.getAttribute("aria-disabled") === "true";
}

export function roving(
  node: HTMLElement,
  initial: RovingOptions,
): { update(o: RovingOptions): void; destroy(): void } {
  let options = initial;
  let lastFocused: HTMLElement | null = null;

  function items(): HTMLElement[] {
    return Array.from(node.querySelectorAll<HTMLElement>(options.selector)).filter(
      (el) => !isDisabled(el) && !el.closest(".hidden,[hidden]"),
    );
  }

  function setTabStop(stop: HTMLElement | null): void {
    for (const el of node.querySelectorAll<HTMLElement>(options.selector)) {
      el.tabIndex = el === stop ? 0 : -1;
    }
  }

  function sync(): void {
    const list = items();
    if (list.length === 0) return;
    const requested = options.current?.() ?? null;
    let stop: HTMLElement;
    if (requested && list.includes(requested as HTMLElement)) stop = requested as HTMLElement;
    else if (lastFocused && list.includes(lastFocused)) stop = lastFocused;
    else stop = list[0]!;
    setTabStop(stop);
  }

  function moveTo(item: HTMLElement): void {
    setTabStop(item);
    item.focus();
    options.activate?.(item);
  }

  /**
   * The item in the adjacent row, nearest horizontally to `from`. Null when every rect is empty
   * (jsdom), so the caller falls back to linear movement.
   */
  function gridTarget(list: HTMLElement[], from: HTMLElement, direction: -1 | 1): HTMLElement | null {
    const rects = list.map((el) => el.getBoundingClientRect());
    if (rects.every((r) => r.width === 0 && r.height === 0 && r.top === 0 && r.left === 0)) {
      return null;
    }
    const rows = [...new Set(rects.map((r) => Math.round(r.top)))].sort((a, b) => a - b);
    const fromRect = rects[list.indexOf(from)]!;
    let nextRow = rows.indexOf(Math.round(fromRect.top)) + direction;
    if (nextRow < 0 || nextRow >= rows.length) {
      if (!(options.wrap ?? true)) return from;
      nextRow = (nextRow + rows.length) % rows.length;
    }
    const rowTop = rows[nextRow]!;
    const centre = fromRect.left + fromRect.width / 2;
    let best = from;
    let bestDistance = Infinity;
    for (let i = 0; i < list.length; i++) {
      const r = rects[i]!;
      if (Math.round(r.top) !== rowTop) continue;
      const distance = Math.abs(r.left + r.width / 2 - centre);
      if (distance < bestDistance) {
        bestDistance = distance;
        best = list[i]!;
      }
    }
    return best;
  }

  function onkeydown(e: KeyboardEvent): void {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const source = e.target;
    if (!(source instanceof Element)) return;
    if (source.closest("input,textarea,select,[contenteditable]")) return;
    if (!NAV_KEYS.has(e.key)) return;

    const list = items();
    const index = list.findIndex((el) => el === source || el.contains(source));
    if (index === -1) return;
    const from = list[index]!;
    const wrap = options.wrap ?? true;
    const step = (direction: -1 | 1): HTMLElement => {
      let next = index + direction;
      if (next < 0 || next >= list.length) {
        if (!wrap) return from;
        next = (next + list.length) % list.length;
      }
      return list[next]!;
    };

    let target: HTMLElement | null = null;
    if (e.key === "Home") target = list[0]!;
    else if (e.key === "End") target = list[list.length - 1]!;
    else if (options.orientation === "horizontal") {
      if (e.key === "ArrowLeft") target = step(-1);
      else if (e.key === "ArrowRight") target = step(1);
    } else if (options.orientation === "vertical") {
      if (e.key === "ArrowUp") target = step(-1);
      else if (e.key === "ArrowDown") target = step(1);
    } else if (e.key === "ArrowLeft") target = step(-1);
    else if (e.key === "ArrowRight") target = step(1);
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const direction = e.key === "ArrowUp" ? -1 : 1;
      target = gridTarget(list, from, direction) ?? step(direction);
    }

    if (!target) return;
    e.preventDefault();
    e.stopPropagation();
    moveTo(target);
  }

  function onfocusin(e: FocusEvent): void {
    const t = e.target;
    if (t instanceof HTMLElement && items().includes(t)) {
      lastFocused = t;
      sync();
    }
  }

  const observer = new MutationObserver(() => sync());
  observer.observe(node, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["disabled", "aria-disabled", "aria-current", "aria-selected", "aria-pressed", "class"],
  });
  node.addEventListener("keydown", onkeydown);
  node.addEventListener("focusin", onfocusin);
  node.dataset.roving = "";
  sync();

  return {
    update(o: RovingOptions) {
      options = o;
      sync();
    },
    destroy() {
      observer.disconnect();
      node.removeEventListener("keydown", onkeydown);
      node.removeEventListener("focusin", onfocusin);
      delete node.dataset.roving;
    },
  };
}
