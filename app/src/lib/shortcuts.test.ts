import { describe, expect, it } from "vitest";
import type { KeyLike } from "./keymap";
import {
  KEY_HINTS,
  SHORTCUT_LIST,
  acceleratorFor,
  formatShortcut,
  matchShortcut,
  shortcut,
  type Combo,
  type Platform,
} from "./shortcuts";

const PLATFORMS: [string, Platform][] = [
  ["MacIntel", "mac"],
  ["Linux x86_64", "other"],
];

/** The key event that a combo produces on the platform, with only its own modifiers down. */
function eventFor(combo: Combo, platform: Platform): KeyLike {
  const mac = platform === "mac";
  return {
    key: combo.key,
    metaKey: !!combo.primary && mac,
    ctrlKey: (!!combo.primary && !mac) || !!combo.ctrl,
    shiftKey: !!combo.shift,
    altKey: !!combo.alt,
  };
}

const ids = SHORTCUT_LIST.map((entry) => entry.id);

describe("shortcut registry", () => {
  for (const [platform, p] of PLATFORMS) {
    it(`matches every combo to its own shortcut on ${platform}`, () => {
      for (const entry of SHORTCUT_LIST) {
        for (const combo of p === "mac" ? entry.mac : entry.other) {
          expect(matchShortcut(eventFor(combo, p), ids, p)).toBe(entry.id);
        }
      }
    });

    it(`has no combo shared by two shortcuts on ${platform}`, () => {
      const keys = SHORTCUT_LIST.flatMap((entry) =>
        (p === "mac" ? entry.mac : entry.other).map(
          (combo) => `${combo.key}|${!!combo.primary}|${!!combo.shift}|${!!combo.alt}|${!!combo.ctrl}`,
        ),
      );
      expect(new Set(keys).size).toBe(keys.length);
    });
  }

  it("labels shortcuts with the platform's glyphs or names", () => {
    expect(formatShortcut("save", "MacIntel")).toBe("⌘S");
    expect(formatShortcut("save", "Linux x86_64")).toBe("Ctrl+S");
    expect(formatShortcut("saveAs", "MacIntel")).toBe("⇧⌘S");
    expect(formatShortcut("saveAs", "Win32")).toBe("Ctrl+Shift+S");
    expect(formatShortcut("redo", "MacIntel")).toBe("⇧⌘Z");
    expect(formatShortcut("redo", "Win32")).toBe("Ctrl+Shift+Z");
    expect(formatShortcut("zoomOut", "MacIntel")).toBe("⌘−");
    expect(formatShortcut("clearKeys", "MacIntel")).toBe("Delete");
    expect(formatShortcut("nextRegion", "MacIntel")).toBe("⌃Tab");
    expect(formatShortcut("nextRegion", "Linux x86_64")).toBe("Ctrl+Tab");
    expect(formatShortcut("previousRegion", "Win32")).toBe("Ctrl+Shift+Tab");
    expect(formatShortcut("workspace3", "MacIntel")).toBe("⌘3");
    expect(formatShortcut("renameLayer", "MacIntel")).toBe("⌘R");
    expect(formatShortcut("renameLayer", "Linux x86_64")).toBe("Ctrl+R");
    expect(formatShortcut("contextMenu", "MacIntel")).toBe("⌥Enter");
    expect(formatShortcut("contextMenu", "Win32")).toBe("Alt+Enter");
    expect(formatShortcut("selectAll", "MacIntel")).toBe("⌘A");
    expect(formatShortcut("selectAll", "Linux x86_64")).toBe("Ctrl+A");
    expect(shortcut("selectAll").label).toBe("Select all");
    expect(formatShortcut("findKeycode", "MacIntel")).toBe("⌘F");
    expect(formatShortcut("findKeycode", "Linux x86_64")).toBe("Ctrl+F");
    expect(formatShortcut("shortcuts", "MacIntel")).toBe("⌘/");
    expect(formatShortcut("shortcuts", "Win32")).toBe("Ctrl+/");
    expect(shortcut("findKeycode")).toMatchObject({ label: "Find a keycode", inText: true, scope: "global" });
    expect(shortcut("shortcuts").label).toBe("Keyboard shortcuts");
  });

  it("matches Cmd+F and Ctrl+/ on their platforms only", () => {
    const cmdF: KeyLike = { key: "f", metaKey: true, ctrlKey: false, shiftKey: false, altKey: false };
    const ctrlF: KeyLike = { key: "f", metaKey: false, ctrlKey: true, shiftKey: false, altKey: false };
    const cmdSlash: KeyLike = { key: "/", metaKey: true, ctrlKey: false, shiftKey: false, altKey: false };
    const ctrlSlash: KeyLike = { key: "/", metaKey: false, ctrlKey: true, shiftKey: false, altKey: false };
    expect(matchShortcut(cmdF, ids, "mac")).toBe("findKeycode");
    expect(matchShortcut(ctrlF, ids, "mac")).toBeNull();
    expect(matchShortcut(ctrlF, ids, "other")).toBe("findKeycode");
    expect(matchShortcut(cmdSlash, ids, "mac")).toBe("shortcuts");
    expect(matchShortcut(ctrlSlash, ids, "other")).toBe("shortcuts");
    expect(matchShortcut(ctrlSlash, ids, "mac")).toBeNull();
  });

  it("matches nothing for Ctrl+Alt+S on Linux", () => {
    const e: KeyLike = { key: "s", ctrlKey: true, metaKey: false, shiftKey: false, altKey: true };
    expect(matchShortcut(e, ids, "other")).toBeNull();
  });
});

describe("key hints", () => {
  it("lists no F-key text", () => {
    for (const hint of KEY_HINTS) {
      for (const text of [hint.label, hint.keys.mac, hint.keys.other]) {
        expect(text).not.toMatch(/\bF\d+\b/);
      }
    }
  });
});

describe("acceleratorFor", () => {
  it("gives the first mac combo as a Tauri accelerator", () => {
    expect(acceleratorFor("saveAs")).toBe("CmdOrCtrl+Shift+S");
    expect(acceleratorFor("nextRegion")).toBe("Ctrl+Tab");
    expect(acceleratorFor("workspace3")).toBe("CmdOrCtrl+3");
    expect(acceleratorFor("zoomOut")).toBe("CmdOrCtrl+-");
  });

  it("returns null for an unknown id", () => {
    expect(acceleratorFor("noSuchShortcut")).toBeNull();
  });
});
