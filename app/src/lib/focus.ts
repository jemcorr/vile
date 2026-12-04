const scopes: HTMLElement[] = [];
let fallback: (() => void) | null = null;

/** Set what receives focus when the last open scope closes and its opener is gone. */
export function setFocusFallback(fn: (() => void) | null): void {
  fallback = fn;
}

/** Keep keyboard focus inside a transient dialog or menu and return it on close. */
export function focusScope(node: HTMLElement, onEscape: () => void) {
  scopes.push(node);
  const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const controls = () =>
    [
      ...node.querySelectorAll<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
      ),
    ].filter((item) => !item.closest("[hidden], .hidden, details:not([open])"));
  const initial = () =>
    node.matches("[data-autofocus]") ? node : node.querySelector<HTMLElement>("[data-autofocus]:not(:disabled)");
  queueMicrotask(() => {
    if (scopes.at(-1) === node) (initial() ?? controls()[0] ?? node).focus();
  });
  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onEscape();
    } else if (event.key === "Tab") {
      event.preventDefault();
      if (scopes.at(-1) !== node) return;
      const items = controls();
      if (!items.length) return;
      const index = items.indexOf(document.activeElement as HTMLElement);
      const next =
        index < 0
          ? event.shiftKey
            ? items.length - 1
            : 0
          : (index + (event.shiftKey ? -1 : 1) + items.length) % items.length;
      items[next]!.focus();
    }
  }
  function keepFocus(event: FocusEvent) {
    if (scopes.at(-1) === node && event.target instanceof Node && !node.contains(event.target))
      (initial() ?? controls()[0] ?? node).focus();
  }
  // Focus the container, never a control: a user may be holding keys when the focused control disappears.
  function focusContainer() {
    if (!node.hasAttribute("tabindex")) node.setAttribute("tabindex", "-1");
    node.focus();
  }
  function repairFocus() {
    queueMicrotask(() => {
      if (scopes.at(-1) !== node) return;
      const active = document.activeElement;
      if (!node.contains(active) || active === document.body) focusContainer();
    });
  }
  const observer = new MutationObserver(repairFocus);
  observer.observe(node, { childList: true, subtree: true, attributes: true, attributeFilter: ["disabled"] });
  node.addEventListener("focusout", repairFocus);
  node.addEventListener("keydown", keydown);
  document.addEventListener("focusin", keepFocus);
  return {
    destroy() {
      scopes.splice(scopes.indexOf(node), 1);
      observer.disconnect();
      node.removeEventListener("focusout", repairFocus);
      node.removeEventListener("keydown", keydown);
      document.removeEventListener("focusin", keepFocus);
      if (previous?.isConnected) queueMicrotask(() => previous.focus());
      else if (!scopes.length && fallback) {
        const run = fallback;
        queueMicrotask(run);
      }
    },
  };
}
