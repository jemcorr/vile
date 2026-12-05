// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount, tick } from "svelte";
import ApplySheet from "./ApplySheet.svelte";
import type { ApplyProgress, ApplyReview, ApplyVerdict } from "../lib/types";

const fake = vi.hoisted(() => ({
  api: { applyReview: vi.fn(), applyApprove: vi.fn() },
  emit: null as null | ((p: unknown) => void),
  unlisten: vi.fn(),
}));
vi.mock("../lib/api", () => ({ api: fake.api, errorText: (e: unknown) => String(e) }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (_name: string, handler: (event: { payload: unknown }) => void) => {
    fake.emit = (payload) => handler({ payload });
    return Promise.resolve(fake.unlisten);
  },
}));

let mounted: ReturnType<typeof mount> | undefined;
const props = { ondone: vi.fn(), onpick: vi.fn(), oncancel: vi.fn(), onwriting: vi.fn() };
async function settle() {
  for (let i = 0; i < 6; i++) {
    await Promise.resolve();
    await tick();
  }
}
async function open() {
  mounted = mount(ApplySheet, {
    target: document.body,
    props: { path: "sim:0", keyboardName: "Corne v4", ...props },
  });
  await settle();
}
function text(): string {
  return document.body.textContent?.replace(/\s+/g, " ") ?? "";
}
function button(label: string | RegExp): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find((b) =>
    typeof label === "string" ? b.textContent?.trim() === label : label.test(b.textContent ?? ""),
  );
  if (!found) throw new Error(`no button ${label}: ${text()}`);
  return found;
}
function emit(p: ApplyProgress) {
  fake.emit!(p);
}

const counts = { reads: 1200, writes: 3, unlocks: 0 };
function review(over: Partial<ApplyReview> = {}): ApplyReview {
  return {
    device: { path: "sim:0", product: "Corne v4" },
    summary: "",
    changes: [
      {
        field: "layer 0 r0c1",
        section: "keymap",
        from: "KC_B",
        to: "KC_L",
        keycode: true,
        unlock: false,
      },
      {
        field: "combo 4",
        section: "combos",
        from: "[] -> KC_NO",
        to: "[KC_F21 + KC_F22] -> KC_F23",
        keycode: false,
        unlock: false,
      },
      {
        field: "setting 19",
        section: "settings",
        from: "80",
        to: "81",
        keycode: false,
        unlock: false,
      },
    ],
    sections: [
      { section: "keymap", changes: 1 },
      { section: "combos", changes: 1 },
      { section: "settings", changes: 1 },
    ],
    noop: false,
    conflicts: 0,
    blocked: null,
    unlock: null,
    digest: "ab".repeat(32),
    counts,
    ...over,
  };
}
function verdict(over: Partial<ApplyVerdict> = {}): ApplyVerdict {
  return {
    fields: [{ field: "layer 0 r0c1", state: "verified" }],
    unplanned: [],
    write: ["Write: verified by read-back and by a full read of the keyboard."],
    relocked: false,
    lockError: null,
    synchronized: true,
    journal: "/data/journals/apply-1",
    counts,
    ...over,
  };
}

beforeEach(() => {
  fake.api.applyReview.mockReset();
  fake.api.applyApprove.mockReset();
  fake.emit = null;
  for (const f of Object.values(props)) f.mockReset();
});
afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = undefined;
  document.body.innerHTML = "";
});

describe("ApplySheet", () => {
  it("reviews every section, then writes the reviewed plan with its digest", async () => {
    fake.api.applyReview.mockResolvedValue(review());
    fake.api.applyApprove.mockResolvedValue(verdict());
    await open();
    expect(fake.api.applyReview).toHaveBeenCalledWith("sim:0", null);
    expect(text()).toContain("KC_B→KC_L");
    expect(text()).not.toContain("not written");
    const write = button("Write 3 changes");
    expect(write.disabled).toBe(false);
    write.click();
    await settle();
    expect(fake.api.applyApprove).toHaveBeenCalledWith("sim:0", null, "ab".repeat(32));
    expect(text()).toContain("Synchronized: the keyboard holds the intended value.");
    expect(fake.unlisten).toHaveBeenCalled();
    button("Done").click();
    expect(props.ondone).toHaveBeenCalled();
  });

  it("reports the write as running until it ends", async () => {
    fake.api.applyReview.mockResolvedValue(review());
    let finish: (v: ApplyVerdict) => void = () => {};
    fake.api.applyApprove.mockReturnValue(new Promise<ApplyVerdict>((resolve) => (finish = resolve)));
    await open();
    button("Write 3 changes").click();
    await settle();
    expect(props.onwriting).toHaveBeenLastCalledWith(true);
    finish(verdict());
    await settle();
    expect(props.onwriting).toHaveBeenLastCalledWith(false);
  });

  it("reviews again with the ticked sections only", async () => {
    fake.api.applyReview.mockResolvedValue(review());
    await open();
    const boxes = [...document.querySelectorAll<HTMLInputElement>("input[type=checkbox]")];
    expect(boxes.map((b) => b.checked)).toEqual([true, true, true]);
    fake.api.applyReview.mockResolvedValue(review({ changes: review().changes.slice(1) }));
    boxes[0]!.click();
    await settle();
    expect(fake.api.applyReview).toHaveBeenLastCalledWith("sim:0", ["combos", "settings"]);
    expect(button("Write 2 changes").disabled).toBe(false);
    fake.api.applyApprove.mockResolvedValue(verdict());
    button("Write 2 changes").click();
    await settle();
    expect(fake.api.applyApprove).toHaveBeenCalledWith(
      "sim:0",
      ["combos", "settings"],
      "ab".repeat(32),
    );
  });

  it("offers encoders, layout options and macros ticked, with the macro unlock", async () => {
    const change = (
      field: string,
      section: ApplyReview["sections"][0]["section"],
      unlock: boolean,
    ) => ({
      field,
      section,
      from: "a",
      to: "b",
      keycode: false,
      unlock,
    });
    fake.api.applyReview.mockResolvedValue(
      review({
        changes: [
          change("encoder 1 0 cw", "encoders", false),
          change("layout options", "layout-options", false),
          change("macros", "macros", true),
        ],
        sections: [
          { section: "encoders", changes: 1 },
          { section: "layout-options", changes: 1 },
          { section: "macros", changes: 1 },
        ],
        unlock: {
          steps: ["macros"],
          keys: [],
          keysText: "r0c0 and r0c1",
          seconds: 8,
          timeoutS: 30,
        },
      }),
    );
    await open();
    const labels = [...document.querySelectorAll("fieldset.sections label")];
    expect(labels.map((l) => l.textContent?.replace(/\s+/g, " ").trim())).toEqual([
      "Encoders · 1",
      "Layout options · 1",
      "Macros · 1",
    ]);
    const boxes = [...document.querySelectorAll<HTMLInputElement>("input[type=checkbox]")];
    expect(boxes.map((b) => b.checked)).toEqual([true, true, true]);
    expect(text()).toContain("1 change(s) write the macro buffer or a firmware or reset keycode");
  });

  it("prompts for the unlock keys and counts the polls down", async () => {
    const keys = [
      { row: 0, col: 0, label: "r0c0 (KC_NO on layer 0)" },
      { row: 0, col: 1, label: "r0c1 (KC_B on layer 0)" },
    ];
    fake.api.applyReview.mockResolvedValue(
      review({
        changes: [
          {
            field: "layer 6 r0c0",
            section: "keymap",
            from: "KC_TRNS",
            to: "QK_BOOT",
            keycode: true,
            unlock: true,
          },
        ],
        sections: [{ section: "keymap", changes: 1 }],
        unlock: {
          steps: ["layer 6 r0c0"],
          keys,
          keysText: "r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0)",
          seconds: 8,
          timeoutS: 30,
        },
      }),
    );
    let resolve!: (v: ApplyVerdict) => void;
    fake.api.applyApprove.mockReturnValue(new Promise((r) => (resolve = r)));
    await open();
    expect(text()).toContain(
      "hold r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0) for about 8 s",
    );
    button("Write 1 change").click();
    await settle();
    emit({ event: "journal", dir: "/data/journals/apply-2" });
    emit({
      event: "hold",
      keys,
      text: "r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0)",
      timeoutS: 30,
    });
    await settle();
    expect(text()).toContain("Hold r0c0 + r0c1 now");
    expect(text()).toContain("gives up in 30 s");
    emit({ event: "poll", counter: 50, max: 50 });
    emit({ event: "poll", counter: 49, max: 50 });
    emit({ event: "poll", counter: 50, max: 50 });
    await settle();
    expect(text()).toContain("The keys were released: hold them again.");
    emit({ event: "poll", counter: 20, max: 50 });
    await settle();
    expect(text()).toContain("20 of 50 polls left");
    expect(text()).not.toContain("released");
    // Escape cannot stop a write in progress.
    document
      .querySelector<HTMLElement>("[role=dialog]")!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(props.oncancel).not.toHaveBeenCalled();
    emit({ event: "unlocked" });
    emit({ event: "verified", index: 0, total: 1, field: "layer 6 r0c0" });
    emit({ event: "locked", error: null });
    emit({ event: "reading" });
    await settle();
    expect(text()).toContain("Unlocked. You can release the keys.");
    expect(text()).toContain("Writing: 1 of 1 read back as written");
    expect(text()).toContain("Locked again: the keyboard reports itself locked.");
    expect(text()).toContain("Reading the whole keyboard");
    resolve(verdict({ relocked: true }));
    await settle();
    expect(text()).toContain("Synchronized");
  });

  it("blocks a plan the writer refuses and a plan with nothing to write", async () => {
    fake.api.applyReview.mockResolvedValue(
      review({
        blocked: {
          kind: "refused",
          message: "this plan cannot be written: needs unlock",
          counts: null,
          journal: null,
        },
      }),
    );
    await open();
    expect(text()).toContain("vile cannot write this plan");
    expect(text()).toContain("this plan cannot be written: needs unlock");
    expect(button(/^Write/).disabled).toBe(true);
    await unmount(mounted!);
    fake.api.applyReview.mockResolvedValue(review({ noop: true, changes: [], sections: [] }));
    await open();
    expect(text()).toContain("The keyboard already holds this layout.");
    expect(button(/^Write/).disabled).toBe(true);
  });

  it.each([
    ["exclusive_access", "Another program holds the keyboard", "Quit Vial", "Review again"],
    ["unlocked", "The keyboard is unlocked", "plug it back in", "Review again"],
    [
      "other_keyboard",
      "This layout is for another keyboard",
      "Choose the keyboard",
      "Choose keyboard",
    ],
  ])("shows a %s refusal with its recovery", async (kind, title, step, action) => {
    fake.api.applyReview.mockRejectedValue({
      kind,
      message: `cli message for ${kind}`,
      counts: null,
      journal: null,
    });
    await open();
    expect(text()).toContain(title);
    expect(text()).toContain(`cli message for ${kind}`);
    expect(text()).toContain(step);
    fake.api.applyReview.mockResolvedValue(review());
    button(action).click();
    await settle();
    if (kind === "other_keyboard") expect(props.onpick).toHaveBeenCalled();
    else expect(text()).toContain("Write 3 changes");
  });

  it("asks for a replug after a timed-out unlock", async () => {
    fake.api.applyReview.mockResolvedValue(review());
    fake.api.applyApprove.mockRejectedValue({
      kind: "unlock_timed_out",
      message:
        "the unlock did not complete: the keyboard did not unlock within 30 s; ...; replug it. Nothing was written",
      counts: { reads: 1230, writes: 0, unlocks: 201 },
      journal: "/data/journals/apply-3",
    });
    await open();
    button("Write 3 changes").click();
    await settle();
    expect(text()).toContain("The unlock timed out");
    expect(text()).toContain("Unplug the keyboard and plug it back in before anything else");
    expect(text()).toContain("201 unlock commands");
    expect(text()).toContain("Journal: /data/journals/apply-3");
  });

  it("reports a stopped write that needs reconciling", async () => {
    fake.api.applyReview.mockResolvedValue(review());
    fake.api.applyApprove.mockResolvedValue(
      verdict({
        synchronized: false,
        fields: [{ field: "layer 0 r0c1", state: "unchanged" }],
        write: ["Write: stopped at step 1: EchoWithoutWrite"],
      }),
    );
    await open();
    button("Write 3 changes").click();
    await settle();
    expect(text()).toContain("The keyboard does not hold the plan");
    expect(text()).toContain("not synchronized; do not retry. Keep /data/journals/apply-1");
    expect(text()).toContain("Write: stopped at step 1: EchoWithoutWrite");
    expect(text()).toContain("layer 0 r0c1 unchanged");
    button("Compare with keyboard").click();
    expect(props.ondone).toHaveBeenCalled();
  });

  it("reports a failed relock before the sync state", async () => {
    fake.api.applyReview.mockResolvedValue(review());
    fake.api.applyApprove.mockResolvedValue(verdict({ relocked: true, lockError: "replug it" }));
    await open();
    button("Write 3 changes").click();
    await settle();
    expect(text()).toContain("The keyboard did not lock again");
    expect(text()).not.toContain("Synchronized:");
  });
});
