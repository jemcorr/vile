// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import { mount, tick, unmount } from "svelte";
import Palette from "./Palette.svelte";
import { formatShortcut } from "../lib/shortcuts";

let mounted: ReturnType<typeof mount> | undefined;
afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = undefined;
  document.body.innerHTML = "";
});

it("runs the highlighted command with Enter when several match", async () => {
  const onrun = vi.fn();
  mounted = mount(Palette, {
    target: document.body,
    props: { layerCount: 4, onrun, onclose: vi.fn() },
  });
  await tick();
  const input = document.querySelector<HTMLInputElement>('input[aria-label="command"]')!;
  // "open" matches two commands that work without a layout. Disabled rows never run.
  input.value = "open";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await tick();
  const titles = [...document.querySelectorAll("ul button .command-title")].map(
    (t) => t.textContent,
  );
  expect(titles.length).toBeGreaterThan(1);
  const key = (k: string) =>
    input.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
  key("Enter");
  expect(onrun).toHaveBeenLastCalledWith("open", null);
  key("ArrowDown");
  await tick();
  key("Enter");
  expect(onrun).toHaveBeenLastCalledWith("openKeyboard", null);
});

function mountPalette(onrun = vi.fn(), onclose = vi.fn()) {
  mounted = mount(Palette, {
    target: document.body,
    props: { layerCount: 4, onrun, onclose },
  });
  return { onrun, onclose };
}

function typeQuery(value: string): HTMLInputElement {
  const input = document.querySelector<HTMLInputElement>('input[aria-label="command"]')!;
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  return input;
}

function keyOn(input: HTMLInputElement, key: string): void {
  input.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

it("exposes the command input as a combobox that points at the active option", async () => {
  mountPalette();
  await tick();
  const input = document.querySelector<HTMLInputElement>('input[aria-label="command"]')!;
  expect(input.getAttribute("role")).toBe("combobox");
  expect(input.getAttribute("aria-expanded")).toBe("true");
  expect(input.getAttribute("aria-controls")).toBe("palette-list");
  expect(document.querySelector("#palette-list")?.getAttribute("role")).toBe("listbox");
  expect(input.getAttribute("aria-activedescendant")).toBe("palette-option-open");
  keyOn(input, "ArrowDown");
  await tick();
  expect(input.getAttribute("aria-activedescendant")).toBe("palette-option-openKeyboard");
  expect(document.getElementById("palette-option-openKeyboard")?.getAttribute("aria-selected")).toBe("true");
  expect(document.getElementById("palette-option-open")?.getAttribute("aria-selected")).toBe("false");
});

it("keeps disabled commands reachable and reports the reason instead of running them", async () => {
  const { onrun, onclose } = mountPalette();
  await tick();
  const input = typeQuery("save");
  await tick();
  const option = document.getElementById("palette-option-save")!;
  expect(option.getAttribute("aria-disabled")).toBe("true");
  expect(option.hasAttribute("disabled")).toBe(false);
  keyOn(input, "Enter");
  await tick();
  expect(onrun).not.toHaveBeenCalled();
  expect(onclose).not.toHaveBeenCalled();
  expect(document.querySelector('[role="alert"]')?.textContent).toBe("Open a layout first");
  expect(document.querySelector('[role="dialog"]')).not.toBeNull();
  // Moving the highlight clears the notice.
  keyOn(input, "ArrowDown");
  await tick();
  expect(document.querySelector('[role="alert"]')).toBeNull();
});

it("does not run a disabled command when its row is clicked", async () => {
  const { onrun } = mountPalette();
  await tick();
  typeQuery("save");
  await tick();
  document.getElementById("palette-option-save")!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  await tick();
  expect(onrun).not.toHaveBeenCalled();
  expect(document.querySelector('[role="alert"]')?.textContent).toBe("Open a layout first");
});

it("scrolls the active row into view as arrow keys move it", async () => {
  const seen: string[] = [];
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = vi.fn(function (this: Element) {
    seen.push(this.id);
  });
  try {
    mountPalette();
    await tick();
    const input = document.querySelector<HTMLInputElement>('input[aria-label="command"]')!;
    keyOn(input, "ArrowDown");
    await tick();
    expect(seen.at(-1)).toBe("palette-option-openKeyboard");
  } finally {
    Element.prototype.scrollIntoView = original;
  }
});

it("shows the shortcut help hint in the footer", async () => {
  mountPalette();
  await tick();
  const footer = document.querySelector(".palette-footer");
  expect(footer?.textContent).toContain("All shortcuts");
  expect(footer?.textContent).toContain(formatShortcut("shortcuts", navigator.platform));
});

it("closes when its own shortcut is pressed again", async () => {
  const { onrun, onclose } = mountPalette();
  await tick();
  const input = document.querySelector<HTMLInputElement>('input[aria-label="command"]')!;
  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true, cancelable: true }),
  );
  await tick();
  expect(onclose).toHaveBeenCalledTimes(1);
  expect(onrun).not.toHaveBeenCalled();
});
