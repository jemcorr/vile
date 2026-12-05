import { describe, expect, it } from "vitest";
import { asApplyError, findKeyboard, foldProgress, newRun, unlockFraction } from "./apply";
import type { DeviceDto } from "./types";

describe("apply progress", () => {
  it("counts the unlock polls down and notices released keys", () => {
    let run = newRun(2);
    run = foldProgress(run, { event: "poll", counter: 50, max: 50 });
    expect(run.released).toBe(false);
    expect(unlockFraction(run)).toBe(0);
    run = foldProgress(run, { event: "poll", counter: 40, max: 50 });
    expect(unlockFraction(run)).toBeCloseTo(0.2);
    run = foldProgress(run, { event: "poll", counter: 50, max: 50 });
    expect(run.released).toBe(true);
    run = foldProgress(run, { event: "poll", counter: 49, max: 50 });
    expect(run.released).toBe(false);
    run = foldProgress(run, { event: "unlocked" });
    expect(unlockFraction(run)).toBe(1);
    run = foldProgress(run, { event: "verified", index: 0, total: 2, field: "layer 0 r0c1" });
    expect(run.verified).toEqual(["layer 0 r0c1"]);
  });

  it("keeps a typed rejection and wraps anything else as a device error", () => {
    const e = { kind: "unlocked", message: "m", counts: null, journal: null };
    expect(asApplyError(e)).toEqual(e);
    expect(asApplyError("The device thread stopped")).toEqual({
      kind: "device",
      message: "The device thread stopped",
      counts: null,
      journal: null,
    });
  });
});

describe("findKeyboard", () => {
  const device = (path: string, uid: string | null): DeviceDto => ({
    path,
    vendorId: 0x4653,
    productId: 0x0004,
    product: "Corne v4",
    serial: "vial:f64c2b3c",
    uid,
    vialProtocol: 6,
    error: null,
  });

  it("keeps the keyboard at its path", () => {
    const at = device("hid:2", "1");
    expect(findKeyboard([device("hid:1", "1"), at], "hid:2", "1")).toBe(at);
  });
  it("finds the one keyboard with the UID at a new path", () => {
    const moved = device("hid:7", "1");
    expect(findKeyboard([device("hid:3", "2"), moved], "hid:2", "1")).toBe(moved);
  });
  it("finds nothing when two keyboards share the UID", () => {
    expect(findKeyboard([device("hid:1", "1"), device("hid:7", "1")], "hid:2", "1")).toBeNull();
  });
  it("finds nothing without a UID", () => {
    expect(findKeyboard([device("hid:7", null)], "hid:2", null)).toBeNull();
  });
});
