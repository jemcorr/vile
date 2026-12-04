// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount, tick, unmount } from "svelte";
import LayerBar from "./LayerBar.svelte";
import type { Names } from "../lib/types";

let component: ReturnType<typeof mount> | undefined;
afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.innerHTML = "";
  vi.clearAllMocks();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    await Promise.resolve();
    await tick();
  }
}

const names: Names = { layers: {}, macros: {}, combos: {} };

function render(current: number, layerCount = 4) {
  const handlers = {
    onselect: vi.fn(),
    onmenu: vi.fn(),
    onrename: vi.fn(),
  };
  const target = document.body.appendChild(document.createElement("div"));
  component = mount(LayerBar, {
    target,
    props: { layerCount, current, diff: [], names, ...handlers },
  });
  const tabs = () => [...target.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
  return { handlers, tabs, target };
}

function press(el: Element, key: string, init: KeyboardEventInit = {}): void {
  el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
}

describe("LayerBar", () => {
  it("renders a tablist whose tabs mark the current layer", async () => {
    const { tabs, target } = render(1);
    await settle();
    expect(target.querySelector('[role="tablist"]')).not.toBeNull();
    expect(tabs().map((t) => t.getAttribute("aria-selected"))).toEqual(["false", "true", "false", "false"]);
    expect(tabs()[1]!.getAttribute("aria-current")).toBe("true");
    expect(tabs()[0]!.getAttribute("aria-current")).toBeNull();
    expect(tabs()[1]!.getAttribute("tabindex")).toBe("0");
  });

  it("ArrowRight on the current tab selects the next layer", async () => {
    const { handlers, tabs } = render(1);
    await settle();
    tabs()[1]!.focus();
    press(tabs()[1]!, "ArrowRight");
    expect(handlers.onselect).toHaveBeenCalledWith(2);
  });

  it("End selects the last tab", async () => {
    const { handlers, tabs } = render(0);
    await settle();
    tabs()[0]!.focus();
    press(tabs()[0]!, "End");
    expect(handlers.onselect).toHaveBeenCalledWith(3);
  });

  it("Ctrl+R calls onrename for the tab's layer", async () => {
    const { handlers, tabs } = render(0);
    await settle();
    press(tabs()[2]!, "r", { ctrlKey: true });
    expect(handlers.onrename).toHaveBeenCalledWith(2);
    expect(handlers.onselect).not.toHaveBeenCalled();
  });

  it("Alt+Enter calls onmenu with the tab's layer", async () => {
    const { handlers, tabs } = render(0);
    await settle();
    press(tabs()[3]!, "Enter", { altKey: true });
    expect(handlers.onmenu).toHaveBeenCalledWith(3, expect.any(Number), expect.any(Number));
  });
});
