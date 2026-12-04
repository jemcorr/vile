// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { focusScope, setFocusFallback } from "./focus";

const scopeDestroys: (() => void)[] = [];
const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function dialog(labels: string[]): { node: HTMLElement; buttons: HTMLButtonElement[] } {
  const node = document.createElement("div");
  const buttons = labels.map((label) => {
    const button = document.createElement("button");
    button.textContent = label;
    return button;
  });
  node.append(...buttons);
  document.body.append(node);
  return { node, buttons };
}

function open(node: HTMLElement): void {
  const scope = focusScope(node, vi.fn());
  scopeDestroys.push(() => scope.destroy());
}

function key(target: HTMLElement, init: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(event);
  return event;
}

afterEach(() => {
  while (scopeDestroys.length) scopeDestroys.pop()!();
  setFocusFallback(null);
  document.body.innerHTML = "";
});

describe("focusScope Tab handling", () => {
  it("wraps Tab from the last control to the first and Shift+Tab from the first to the last", async () => {
    const { node, buttons } = dialog(["One", "Two", "Three"]);
    open(node);
    await flush();
    buttons[2]!.focus();
    const wrap = key(buttons[2]!, {});
    expect(wrap.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(buttons[0]);

    const back = key(buttons[0]!, { shiftKey: true });
    expect(back.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(buttons[2]);
  });

  it("moves Tab to the next control from the middle", async () => {
    const { node, buttons } = dialog(["One", "Two", "Three"]);
    open(node);
    await flush();
    buttons[1]!.focus();
    const event = key(buttons[1]!, {});
    expect(event.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(buttons[2]);
  });
});

describe("focusScope focus repair", () => {
  it("keeps focus in the container when the focused control is removed", async () => {
    const { node, buttons } = dialog(["One", "Two"]);
    open(node);
    await flush();
    buttons[1]!.focus();
    buttons[1]!.remove();
    await flush();
    expect(document.activeElement).toBe(node);
    expect(node.getAttribute("tabindex")).toBe("-1");
  });

  it("keeps focus in the container when the focused control is disabled", async () => {
    const { node, buttons } = dialog(["One", "Two"]);
    open(node);
    await flush();
    buttons[1]!.focus();
    const focus = vi.spyOn(node, "focus");
    // jsdom keeps focus on a disabled control and ignores blur() on it, so simulate the browser's
    // move to body and check that the disabled mutation repairs focus onto the container.
    buttons[1]!.disabled = true;
    Object.defineProperty(document, "activeElement", { configurable: true, get: () => document.body });
    await flush();
    delete (document as { activeElement?: unknown }).activeElement;
    expect(focus).toHaveBeenCalled();
    expect(node.getAttribute("tabindex")).toBe("-1");
    expect(document.activeElement).toBe(node);
    expect(document.activeElement).not.toBe(buttons[0]);
  });
});

describe("focusScope destroy", () => {
  it("returns focus to the previously focused outside control", async () => {
    const outside = document.createElement("button");
    document.body.append(outside);
    outside.focus();
    const { node } = dialog(["One"]);
    open(node);
    await flush();
    scopeDestroys.pop()!();
    await flush();
    expect(document.activeElement).toBe(outside);
  });

  it("calls the fallback once when the previous element was removed", async () => {
    const outside = document.createElement("button");
    document.body.append(outside);
    outside.focus();
    const fallback = vi.fn();
    setFocusFallback(fallback);
    const { node } = dialog(["One"]);
    open(node);
    await flush();
    outside.remove();
    scopeDestroys.pop()!();
    await flush();
    expect(fallback).toHaveBeenCalledOnce();
  });
});
