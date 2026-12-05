// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount, tick, unmount } from "svelte";
import Picker from "./Picker.svelte";
import type { KeycodeView, SearchHitDto, ViewModel } from "../lib/types";

const api = vi.hoisted(() => ({
  searchKeycodes: vi.fn(),
  composeKeycode: vi.fn(),
  keycodeView: vi.fn(),
}));
// jsdom has no ResizeObserver. The floating picker observes board and workspace size.
vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
vi.mock("../lib/api", () => ({ api, errorText: String }));
let component: ReturnType<typeof mount> | undefined;
afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.innerHTML = "";
  vi.clearAllMocks();
});
async function settle() {
  for (let i = 0; i < 5; i++) {
    await Promise.resolve();
    await tick();
  }
}
function hit(
  name: string,
  pickerLabel: string,
  summary: string,
  pickerGroup: string,
  code = 0x7000,
): SearchHitDto {
  return {
    name,
    pickerLabel,
    summary,
    pickerGroup,
    description: `Full behavior for ${name}.`,
    insert: name,
    complete: true,
    code,
    label: name,
    category: "Quantum",
    group: "quantum",
    matched: name,
  };
}
const swap = hit("MAGIC_SWAP_CONTROL_CAPSLOCK", "Ctrl / Caps", "Swap keys", "Key remapping");
const audio = hit("AU_ON", "Audio on", "Keyboard sound", "Audio and click sounds");
const restore = hit(
  "MAGIC_UNSWAP_CONTROL_CAPSLOCK",
  "Ctrl / Caps",
  "Restore keys",
  "Key remapping",
);
async function picker(results: SearchHitDto[] = [swap, audio, restore], open = true) {
  const key: KeycodeView = {
    code: 0x7000,
    wire: swap.name,
    label: swap.label,
    description: "Compact inspector heading",
    tooltip: swap.description,
    category: "Quantum",
    parts: { kind: "raw", code: 0x7000 },
  };
  api.searchKeycodes.mockResolvedValue(results);
  api.composeKeycode.mockResolvedValue(key);
  api.keycodeView.mockResolvedValue(key);
  const choose = vi.fn();
  component = mount(Picker, {
    target: document.body,
    props: {
      view: {
        revision: 1,
        layerCount: 4,
        names: { layers: {}, macros: {}, combos: {} },
        macros: [],
      } as unknown as ViewModel,
      onchoose: choose,
      target: "Selected keys",
    },
  });
  await settle();
  if (open) {
    [...document.querySelectorAll<HTMLButtonElement>("nav button")]
      .find((button) => button.textContent === "Quantum")!
      .click();
    await settle();
  }
  return { choose, key };
}

describe("picker presentation", () => {
  it("marks KC_NO and KC_TRNS cards for their theme fills", async () => {
    const no = hit("KC_NO", "No key", "No action", "Basic", 0);
    const transparent = hit("KC_TRNS", "▽", "Use lower layer", "Basic", 1);
    await picker([no, transparent]);

    expect(document.querySelector('[title^="Full behavior for KC_NO"]')?.classList.contains("no-key")).toBe(true);
    expect(document.querySelector(".tile.transparent-key")).not.toBeNull();
  });

  it("groups category families and keeps full behavior and raw names in tooltips", async () => {
    const { choose, key } = await picker();
    expect([...document.querySelectorAll("h3")].map((heading) => heading.textContent)).toEqual([
      "Key remapping",
      "Audio and click sounds",
    ]);
    const group = document.querySelector('[aria-label="Key remapping"]')!;
    expect([...group.querySelectorAll("small")].map((caption) => caption.textContent)).toEqual([
      "Swap keys",
      "Restore keys",
    ]);
    const tile = group.querySelector<HTMLButtonElement>("button")!;
    expect(tile.querySelector("span")?.textContent).toBe("Ctrl / Caps");
    expect(tile.title).toBe(`${swap.description}\n${swap.name}`);
    expect(tile.getAttribute("aria-label")).toContain(swap.name);
    tile.click();
    await settle();
    expect(api.keycodeView).toHaveBeenCalledExactlyOnceWith(swap.name);
    expect(choose).toHaveBeenCalledExactlyOnceWith(key);
  });

  it("uses full behavior for builder previews while keeping their captions short", async () => {
    const { key } = await picker();
    [...document.querySelectorAll<HTMLButtonElement>("nav button")]
      .find((button) => button.textContent === "Layers")!
      .click();
    await settle();
    const preview = document.querySelector<HTMLButtonElement>(".preview")!;
    expect(preview.title).toBe(`${key.tooltip}\n${key.wire}`);
    expect(preview.textContent).not.toContain(key.tooltip);
    expect(preview.textContent).not.toContain(key.description);
  });

  it("keeps ranked search results in order without category group headings", async () => {
    await picker();
    api.searchKeycodes.mockResolvedValue([audio, restore, swap]);
    const input = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    input.value = "anything";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    expect(document.querySelectorAll("h3")).toHaveLength(0);
    expect(
      [...document.querySelectorAll<HTMLButtonElement>(".tiles button")].map(
        (tile) => tile.title.split("\n")[1],
      ),
    ).toEqual([audio.name, restore.name, swap.name]);
  });
  it("picks the highlighted search result with Enter, the first by default", async () => {
    const { choose } = await picker();
    api.searchKeycodes.mockResolvedValue([audio, restore, swap]);
    const input = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    input.value = "anything";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    const highlighted = () =>
      [...document.querySelectorAll<HTMLElement>(".tile.highlighted")].map((t) => t.dataset.hit);
    expect(highlighted()).toEqual([audio.name]);
    const key = (k: string) =>
      input.dispatchEvent(
        new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }),
      );
    key("Enter");
    await settle();
    expect(api.keycodeView).toHaveBeenLastCalledWith(audio.name);
    expect(choose).toHaveBeenCalledTimes(1);

    key("ArrowDown");
    key("ArrowDown");
    key("ArrowDown");
    await settle();
    expect(highlighted()).toEqual([swap.name]);
    key("ArrowUp");
    await settle();
    expect(highlighted()).toEqual([restore.name]);
    key("Enter");
    await settle();
    expect(api.keycodeView).toHaveBeenLastCalledWith(restore.name);
    expect(choose).toHaveBeenCalledTimes(2);

    // A new query starts again at the first result.
    input.value = "other";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    expect(highlighted()).toEqual([audio.name]);
  });
});

describe("picker keyboard", () => {
  it("opens the search popup on canvas-find-keycode and focuses its input", async () => {
    await picker(undefined, false);
    expect(document.querySelector('[data-picker-open="true"]')).toBeNull();

    window.dispatchEvent(new Event("canvas-find-keycode"));
    await settle();
    expect(document.querySelector('[data-picker-open="true"]')).not.toBeNull();
    expect(document.activeElement).toBe(document.querySelector('input[type="search"]'));
  });

  it("returns focus to the element focused before canvas-find-keycode on Escape", async () => {
    await picker(undefined, false);
    const outside = document.createElement("button");
    document.body.append(outside);
    outside.focus();

    window.dispatchEvent(new Event("canvas-find-keycode"));
    await settle();
    const input = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    expect(document.activeElement).toBe(input);

    input.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
    );
    await settle();
    expect(document.querySelector('[data-picker-open="true"]')).toBeNull();
    expect(document.activeElement).toBe(outside);
  });

  it("closes the search popup when canvas-find-keycode fires again", async () => {
    await picker(undefined, false);
    window.dispatchEvent(new Event("canvas-find-keycode"));
    await settle();
    expect(document.querySelector('[data-picker-open="true"]')).not.toBeNull();
    window.dispatchEvent(new Event("canvas-find-keycode"));
    await settle();
    expect(document.querySelector('[data-picker-open="true"]')).toBeNull();
  });

  it("walks a browsed category with arrows and picks the second tile in DOM order", async () => {
    const { choose, key } = await picker();
    const tiles = [...document.querySelectorAll<HTMLElement>(".results .tile")].map(
      (tile) => tile.dataset.hit,
    );
    expect(tiles).toEqual([swap.name, restore.name, audio.name]);

    const input = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    const press = (k: string) =>
      input.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
    press("ArrowDown");
    await settle();
    press("Enter");
    await settle();
    expect(api.keycodeView).toHaveBeenLastCalledWith(restore.name);
    expect(choose).toHaveBeenCalledExactlyOnceWith(key);
  });

  it("gives the category bar exactly one tab stop", async () => {
    await picker();
    expect(document.querySelectorAll('.floating-category-bar button[tabindex="0"]')).toHaveLength(1);
  });

  it("keeps the popup open on Escape inside the results grid and returns focus to the input", async () => {
    await picker();
    const tile = document.querySelector<HTMLButtonElement>(".results .tile")!;
    tile.focus();
    tile.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
    );
    await settle();
    expect(document.querySelector('[data-picker-open="true"]')).not.toBeNull();
    expect(document.activeElement).toBe(document.querySelector('input[type="search"]'));
  });
});
