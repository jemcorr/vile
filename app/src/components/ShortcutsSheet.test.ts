// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount, unmount, tick } from "svelte";
import ShortcutsSheet from "./ShortcutsSheet.svelte";
import { KEY_HINTS, SHORTCUT_LIST } from "../lib/shortcuts";

vi.mock("../lib/api", () => ({ api: {}, errorText: (e: unknown) => String(e) }));

let mounted: ReturnType<typeof mount> | undefined;
afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = undefined;
  document.body.innerHTML = "";
});

async function open(oncancel = vi.fn()) {
  mounted = mount(ShortcutsSheet, { target: document.body, props: { oncancel } });
  await tick();
  return oncancel;
}
function sheetText(): string {
  return document.querySelector(".shortcuts-sheet")?.textContent?.replace(/\s+/g, " ") ?? "";
}
function filter(value: string): void {
  const input = document.querySelector<HTMLInputElement>('input[aria-label="Filter shortcuts"]')!;
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}
function rowLabels(): string[] {
  return [...document.querySelectorAll(".shortcut-row > span:first-child")].map((el) => el.textContent?.trim() ?? "");
}

describe("ShortcutsSheet", () => {
  it("renders every registry and hint label", async () => {
    await open();
    const labels = rowLabels();
    for (const entry of SHORTCUT_LIST) expect(labels).toContain(entry.label);
    for (const hint of KEY_HINTS) expect(labels).toContain(hint.label);
  });

  it("filters rows by label and by key text", async () => {
    await open();
    filter("zoom");
    await tick();
    const labels = rowLabels();
    expect(labels.length).toBeGreaterThan(0);
    for (const label of labels) expect(label.toLowerCase()).toContain("zoom");
  });

  it("shows an empty message when nothing matches", async () => {
    await open();
    filter("no such shortcut xyz");
    await tick();
    expect(document.querySelector(".shortcut-row")).toBeNull();
    expect(sheetText()).toContain("No shortcuts match.");
  });

  it("calls oncancel on Escape", async () => {
    const oncancel = await open();
    document.querySelector(".shortcuts-sheet")!.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
    expect(oncancel).toHaveBeenCalled();
  });

  it("calls oncancel on Ctrl+/ on a non-mac platform", async () => {
    const oncancel = await open();
    document.querySelector(".shortcuts-sheet")!.dispatchEvent(
      new KeyboardEvent("keydown", { key: "/", ctrlKey: true, bubbles: true }),
    );
    expect(oncancel).toHaveBeenCalledOnce();
  });

  it("shows no F-key text", async () => {
    await open();
    expect(sheetText()).not.toMatch(/\bF\d+\b/);
  });
});
