import { describe, expect, it } from "vitest";
import { asApplyError, foldProgress, newRun, unlockFraction } from "./apply";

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
