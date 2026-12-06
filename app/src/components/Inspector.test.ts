// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount, tick, unmount } from "svelte";
import Inspector from "./Inspector.svelte";
import Modifiers from "./Modifiers.svelte";
import type { KeycodeView, ViewModel } from "../lib/types";
import { ui } from "../lib/state.svelte";

const api = vi.hoisted(() => ({ keycodeView: vi.fn() }));
vi.mock("../lib/api", () => ({ api, errorText: String }));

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

function press(el: Element, key: string, init: KeyboardEventInit = {}): void {
  el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
}

/** A basic tap key with no hold and no tap modifier, so both hold options are enabled. */
function basicKey(): KeycodeView {
  return {
    code: 4,
    wire: "KC_A",
    label: "A",
    description: "A",
    tooltip: "Letter A",
    category: "Basic",
    parts: { kind: "tap", base: 4, wrapMods: 0, hold: { kind: "none" } },
  };
}

/** A key with a tap modifier. Hold options become disabled because canHold requires wrapMods 0. */
function modifiedKey(): KeycodeView {
  return { ...basicKey(), parts: { kind: "tap", base: 4, wrapMods: 2, hold: { kind: "none" } } };
}

function render(keys: KeycodeView[] = [basicKey()]) {
  api.keycodeView.mockResolvedValue(basicKey());
  const onpatch = vi.fn();
  const onbase = vi.fn();
  const target = document.body.appendChild(document.createElement("div"));
  component = mount(Inspector, {
    target,
    props: { keys, layerCount: 4, onpatch, onbase },
  });
  const holdRadios = () =>
    [...target.querySelectorAll<HTMLButtonElement>('[aria-label="Hold modifier"] [role="radio"]')];
  return { onpatch, holdRadios, target };
}

describe("Inspector hold modifier radiogroup", () => {
  it("ArrowRight on the focused first Hold radio moves focus to the next enabled radio without patching", async () => {
    const { onpatch, holdRadios } = render();
    await settle();
    const [none, mod] = holdRadios();
    none!.focus();
    press(none!, "ArrowRight");
    expect(document.activeElement).toBe(mod);
    expect(onpatch).not.toHaveBeenCalled();
  });

  it("Space or Enter on the focused radio applies it once through the button click", async () => {
    const { onpatch, holdRadios } = render();
    await settle();
    const [, mod] = holdRadios();
    // ArrowRight moves focus only. The browser's Space or Enter on a focused button fires click,
    // which jsdom does not do on keydown, so .click() stands in for it.
    press(holdRadios()[0]!, "ArrowRight");
    expect(document.activeElement).toBe(mod);
    mod!.click();
    await settle();
    expect(onpatch).toHaveBeenCalledExactlyOnceWith({ hold: { kind: "mod", mods: 8 } });
  });

  it("a disabled Hold option is skipped by ArrowRight", async () => {
    // With a tap modifier present, Mod and Layer are disabled. ArrowRight from None must never
    // land on either of them.
    const { onpatch, holdRadios } = render([modifiedKey()]);
    await settle();
    const radios = holdRadios();
    expect(radios.map((radio) => radio.disabled)).toEqual([false, true, true]);
    radios[0]!.focus();
    press(radios[0]!, "ArrowRight");
    expect(document.activeElement).not.toBe(radios[1]);
    expect(document.activeElement).not.toBe(radios[2]);
    expect(onpatch).not.toHaveBeenCalled();
  });
});

describe("Modifiers", () => {
  function renderModifiers(props: { value?: number | null; disabled?: boolean; reason?: string } = {}) {
    const onchange = vi.fn();
    const target = document.body.appendChild(document.createElement("div"));
    component = mount(Modifiers, {
      target,
      props: { value: 0, onchange, ...props },
    });
    const toggles = () =>
      [...target.querySelectorAll<HTMLButtonElement>('[aria-label="Modifiers"] button')];
    const group = () => target.querySelector<HTMLElement>('[role="group"]')!;
    return { onchange, toggles, group };
  }

  it("exactly one modifier toggle takes the tab stop", async () => {
    const { toggles } = renderModifiers();
    await settle();
    const stops = toggles().filter((button) => button.tabIndex === 0);
    expect(stops).toHaveLength(1);
    expect(toggles()).toHaveLength(4);
  });

  it("a disabled modifier group is reachable and is labelled with its reason", async () => {
    const reason = "Remove the hold modifier before adding a tap modifier";
    const { group } = renderModifiers({ disabled: true, reason });
    await settle();
    expect(group().getAttribute("tabindex")).toBe("0");
    expect(group().getAttribute("aria-label")).toBe(reason);
  });
});

describe("Inspector slot contents", () => {
  afterEach(() => {
    ui.view = null;
    ui.jump = null;
  });
  function slotKey(code: number): KeycodeView {
    return {
      code,
      wire: `0x${code.toString(16)}`,
      label: "slot",
      description: "Slot key",
      tooltip: "Plays a slot.",
      category: "Macros",
      parts: { kind: "tap", base: code, wrapMods: 0, hold: { kind: "none" } },
    };
  }
  function slotView(): ViewModel {
    return {
      macros: [
        {
          index: 0,
          actions: [
            { kind: "down", keys: ["KC_LSFT"], text: "", delay: 0 },
            { kind: "tap", keys: ["KC_A"], text: "", delay: 0 },
            { kind: "text", keys: [], text: "hello", delay: 0 },
            { kind: "delay", keys: [], text: "", delay: 50 },
            { kind: "up", keys: ["KC_LSFT"], text: "", delay: 0 },
          ],
        },
        { index: 1, actions: [] },
      ],
      tapDances: [{ index: 1, onTap: "KC_A", onHold: "KC_LCTL", onDoubleTap: "KC_NO", onTapHold: "KC_NO", tappingTerm: 200 }],
      names: { layers: {}, macros: {}, combos: {} },
      keycodes: {
        "macro[0][0][1]": { label: "Shift" },
        "macro[0][1][1]": { label: "A" },
        "macro[0][4][1]": { label: "Shift" },
        "tap_dance[1][0]": { label: "A" },
        "tap_dance[1][1]": { label: "Ctrl" },
      },
    } as unknown as ViewModel;
  }

  it("shows every macro action and opens the macro in its editor", async () => {
    ui.view = slotView();
    const { target } = render([slotKey(0x7700)]);
    await settle();
    expect(target.querySelector(".slot-contents")?.textContent).toBe('↓Shift A "hello" 50 ms ↑Shift');
    target.querySelector<HTMLButtonElement>('button[aria-label="Edit macro 0"]')!.click();
    expect(ui.jump).toEqual({ kind: "slot", panel: "macros", index: 0 });
  });

  it("shows every set tap dance action and opens the tap dance in its editor", async () => {
    ui.view = slotView();
    const { target } = render([slotKey(0x5701)]);
    await settle();
    expect(target.querySelector(".slot-contents")?.textContent).toBe("Tap A · Hold Ctrl");
    target.querySelector<HTMLButtonElement>('button[aria-label="Edit tap dance 1"]')!.click();
    expect(ui.jump).toEqual({ kind: "slot", panel: "tapDances", index: 1 });
  });

  it("marks an empty slot and still offers to edit it", async () => {
    ui.view = slotView();
    const { target } = render([slotKey(0x7701)]);
    await settle();
    const contents = target.querySelector(".slot-contents")!;
    expect(contents.textContent).toBe("Empty");
    expect(contents.classList).toContain("empty");
    expect(target.querySelector('button[aria-label="Edit macro 1"]')).not.toBeNull();
  });

  it("shows no slot section for other keys, several keys or a missing slot", async () => {
    ui.view = slotView();
    const { target } = render([basicKey()]);
    await settle();
    expect(target.querySelector(".slot-detail")).toBeNull();
    await unmount(component!);
    component = undefined;
    const several = render([slotKey(0x7700), slotKey(0x7701)]);
    await settle();
    expect(several.target.querySelector(".slot-detail")).toBeNull();
    await unmount(component!);
    component = undefined;
    const missing = render([slotKey(0x7705)]);
    await settle();
    expect(missing.target.querySelector(".slot-detail")).toBeNull();
  });
});
