// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { roving, type RovingOptions } from "./roving";

afterEach(() => {
  document.body.innerHTML = "";
});

function setup(options: Partial<RovingOptions> = {}, html = "") {
  const markup =
    html ||
    `<button>A</button><button disabled>B</button><button>C</button><button>D</button>`;
  document.body.innerHTML = `<div id="group">${markup}</div>`;
  const node = document.getElementById("group") as HTMLElement;
  const handle = roving(node, { selector: "button", orientation: "horizontal", ...options });
  const buttons = () => [...node.querySelectorAll<HTMLButtonElement>("button")];
  return { node, handle, buttons };
}

function press(target: Element, key: string, init: KeyboardEventInit = {}): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(event);
  return event;
}

describe("roving tab stop", () => {
  it("gives tabindex 0 to exactly one item, the first enabled one, and marks the node", () => {
    const { node, buttons } = setup();
    const stops = buttons().filter((b) => b.getAttribute("tabindex") === "0");
    expect(stops).toHaveLength(1);
    expect(stops[0]).toBe(buttons()[0]);
    expect(buttons()[2]!.getAttribute("tabindex")).toBe("-1");
    expect(node.dataset.roving).toBe("");
  });

  it("ArrowRight skips a disabled item", () => {
    const { buttons } = setup();
    buttons()[0]!.focus();
    press(buttons()[0]!, "ArrowRight");
    expect(document.activeElement).toBe(buttons()[2]);
  });

  it("Home and End go to the first and last items", () => {
    const { buttons } = setup();
    buttons()[0]!.focus();
    press(buttons()[0]!, "End");
    expect(document.activeElement).toBe(buttons()[3]);
    press(buttons()[3]!, "Home");
    expect(document.activeElement).toBe(buttons()[0]);
  });

  it("wraps at both ends when wrap is on", () => {
    const { buttons } = setup({ wrap: true });
    buttons()[3]!.focus();
    press(buttons()[3]!, "ArrowRight");
    expect(document.activeElement).toBe(buttons()[0]);
    press(buttons()[0]!, "ArrowLeft");
    expect(document.activeElement).toBe(buttons()[3]);
  });

  it("clamps at the ends when wrap is off", () => {
    const { buttons } = setup({ wrap: false });
    buttons()[3]!.focus();
    const event = press(buttons()[3]!, "ArrowRight");
    expect(document.activeElement).toBe(buttons()[3]);
    expect(event.defaultPrevented).toBe(true);
  });

  it("calls activate with the item that receives focus", () => {
    const activate = vi.fn();
    const { buttons } = setup({ activate });
    buttons()[0]!.focus();
    press(buttons()[0]!, "ArrowRight");
    expect(activate).toHaveBeenCalledWith(buttons()[2]);
  });

  it("ignores keys that come from an input inside the group", () => {
    const { node, buttons } = setup({}, `<button>A</button><input /><button>C</button>`);
    const input = node.querySelector("input")!;
    input.focus();
    const event = press(input, "ArrowRight");
    expect(document.activeElement).toBe(input);
    expect(event.defaultPrevented).toBe(false);
    expect(buttons()[0]!.getAttribute("tabindex")).toBe("0");
  });

  it("re-syncs the tab stop when an item is added and the current one changes", async () => {
    const { node, buttons } = setup({ current: () => document.querySelector("#group .sel") });
    buttons()[0]!.classList.add("sel");
    await Promise.resolve();
    expect(buttons()[0]!.getAttribute("tabindex")).toBe("0");
    buttons()[0]!.classList.remove("sel");
    const added = document.createElement("button");
    added.classList.add("sel");
    added.textContent = "E";
    node.appendChild(added);
    await Promise.resolve();
    expect(added.getAttribute("tabindex")).toBe("0");
    expect(buttons()[0]!.getAttribute("tabindex")).toBe("-1");
  });

  it("vertical orientation ignores ArrowLeft and moves on ArrowDown", () => {
    const { buttons } = setup({ orientation: "vertical" });
    buttons()[0]!.focus();
    press(buttons()[0]!, "ArrowLeft");
    expect(document.activeElement).toBe(buttons()[0]);
    press(buttons()[0]!, "ArrowDown");
    expect(document.activeElement).toBe(buttons()[2]);
  });

  it("grid falls back to linear movement when every rect is zero", () => {
    const { buttons } = setup({ orientation: "grid" });
    buttons()[0]!.focus();
    press(buttons()[0]!, "ArrowDown");
    expect(document.activeElement).toBe(buttons()[2]);
    press(buttons()[2]!, "ArrowRight");
    expect(document.activeElement).toBe(buttons()[3]);
  });
});
