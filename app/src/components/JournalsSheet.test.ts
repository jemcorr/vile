// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount, tick } from "svelte";
import JournalsSheet from "./JournalsSheet.svelte";
import type { JournalDto } from "../lib/types";

const fake = vi.hoisted(() => ({
  listJournals: vi.fn(),
  trashJournals: vi.fn(),
  notify: vi.fn(),
}));
vi.mock("../lib/api", () => ({
  api: { listJournals: fake.listJournals, trashJournals: fake.trashJournals },
  errorText: (e: unknown) => String(e),
}));
vi.mock("../lib/state.svelte", () => ({ notify: fake.notify }));

const DAY = 24 * 60 * 60 * 1000;
const now = Date.now();

function journal(over: Partial<JournalDto> & { name: string }): JournalDto {
  return {
    createdMs: now,
    product: "Corne v4",
    uid: "501",
    steps: 2,
    finished: true,
    bytes: 2048,
    readable: true,
    ...over,
  };
}

const recent = journal({ name: "apply-3", createdMs: now - 2 * DAY });
const oldDone = journal({ name: "apply-2", createdMs: now - 40 * DAY, bytes: 300 * 1024 });
const oldInterrupted = journal({
  name: "apply-1",
  createdMs: now - 50 * DAY,
  finished: false,
  bytes: 3 * 1024 * 1024,
});

let mounted: ReturnType<typeof mount> | undefined;
async function settle() {
  for (let i = 0; i < 6; i++) {
    await Promise.resolve();
    await tick();
  }
}
async function open() {
  mounted = mount(JournalsSheet, { target: document.body, props: { oncancel: vi.fn() } });
  await settle();
}
function text(): string {
  return document.body.textContent?.replace(/\s+/g, " ") ?? "";
}
function button(label: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find(
    (b) => b.textContent?.trim() === label,
  );
  if (!found) throw new Error(`no button ${label}: ${text()}`);
  return found;
}
function rows(): HTMLLabelElement[] {
  return [...document.querySelectorAll<HTMLLabelElement>("label.journal-row")];
}
function rowFor(product: string, when: number): HTMLLabelElement {
  const row = rows().find((r) => r.textContent?.includes(new Date(when).toLocaleString()));
  if (!row) throw new Error(`no row for ${product}`);
  return row;
}
function checked(): string[] {
  return rows()
    .filter((r) => r.querySelector("input")!.checked)
    .map((r) => r.querySelector(".when")!.textContent!.trim());
}

beforeEach(() => {
  fake.listJournals.mockReset();
  fake.trashJournals.mockReset();
  fake.notify.mockReset();
});
afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = undefined;
  document.body.innerHTML = "";
});

describe("JournalsSheet", () => {
  it("lists journals newest first and tags interrupted and unreadable ones", async () => {
    fake.listJournals.mockResolvedValue([
      recent,
      oldInterrupted,
      journal({ name: "apply-9", createdMs: 0, readable: false, product: "Unreadable journal" }),
    ]);
    await open();
    expect(fake.listJournals).toHaveBeenCalledOnce();
    expect(rows()).toHaveLength(3);
    const interrupted = rowFor("Corne v4", now - 50 * DAY);
    expect(interrupted.textContent).toContain("Interrupted");
    expect(interrupted.querySelector(".tag")!.getAttribute("title")).toBe(
      "This write did not finish. Its journal holds what the keyboard held before it.",
    );
    expect(text()).toContain("Unreadable");
    expect(text()).toContain("3.0 MB");
    expect(rows()[0]!.textContent).toContain(new Date(now - 2 * DAY).toLocaleString());
  });

  it("shows the empty and error states", async () => {
    fake.listJournals.mockResolvedValue([]);
    await open();
    expect(text()).toContain("No journals.");
    mounted && (await unmount(mounted));
    document.body.innerHTML = "";
    fake.listJournals.mockRejectedValue("disk gone");
    await open();
    expect(text()).toContain("disk gone");
  });

  it("selects only finished journals older than 30 days", async () => {
    fake.listJournals.mockResolvedValue([recent, oldDone, oldInterrupted]);
    await open();
    button("Select older than 30 days").click();
    await settle();
    expect(checked()).toEqual([new Date(oldDone.createdMs).toLocaleString()]);
    expect(text()).toContain("1 selected · 300.0 KB");
    button("Select none").click();
    await settle();
    expect(checked()).toEqual([]);
  });

  it("disables Move to Trash without a selection and warns about interrupted writes", async () => {
    fake.listJournals.mockResolvedValue([recent, oldInterrupted]);
    await open();
    expect(button("Move to Trash").disabled).toBe(true);
    expect(text()).not.toContain("interrupted write");
    rowFor("Corne v4", now - 50 * DAY).querySelector("input")!.click();
    await settle();
    expect(button("Move to Trash").disabled).toBe(false);
    expect(text()).toContain("Includes an interrupted write. You may need it to restore the keyboard.");
  });

  it("moves the selected journals to the Trash, reloads, and reports", async () => {
    fake.listJournals
      .mockResolvedValueOnce([recent, oldDone])
      .mockResolvedValueOnce([recent]);
    fake.trashJournals.mockResolvedValue(1);
    await open();
    rowFor("Corne v4", oldDone.createdMs).querySelector("input")!.click();
    await settle();
    button("Move to Trash").click();
    await settle();
    expect(fake.trashJournals).toHaveBeenCalledWith([oldDone.name]);
    expect(fake.listJournals).toHaveBeenCalledTimes(2);
    expect(fake.notify).toHaveBeenCalledWith("Moved 1 journal to the Trash");
    expect(rows()).toHaveLength(1);
  });

  it("reports a failed move as an error and reloads", async () => {
    fake.listJournals.mockResolvedValue([recent, oldDone]);
    fake.trashJournals.mockRejectedValue("could not move apply-2 to the Trash");
    await open();
    rowFor("Corne v4", oldDone.createdMs).querySelector("input")!.click();
    await settle();
    button("Move to Trash").click();
    await settle();
    expect(fake.notify).toHaveBeenCalledWith("could not move apply-2 to the Trash", true);
    expect(fake.listJournals).toHaveBeenCalledTimes(2);
  });
});
