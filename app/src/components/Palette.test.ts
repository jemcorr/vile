// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import { mount, tick, unmount } from "svelte";
import Palette from "./Palette.svelte";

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
  input.value = "keyboard";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await tick();
  const titles = [...document.querySelectorAll("ul button .command-title")].map(
    (t) => t.textContent,
  );
  expect(titles.length).toBeGreaterThan(1);
  const key = (k: string) =>
    input.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
  key("Enter");
  expect(onrun).toHaveBeenLastCalledWith("openKeyboard", null);
  key("ArrowDown");
  await tick();
  key("Enter");
  expect(onrun).toHaveBeenLastCalledWith("compareKeyboard", null);
});
