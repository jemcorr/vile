// What the apply sheet shows: section names, refusal titles and recovery
// steps, and the unlock and write progress folded from `apply-progress`.
import { errorText } from "./api";
import type {
  ApplyChange,
  ApplyError,
  ApplyErrorKind,
  ApplyProgress,
  ApplySection,
  DeviceDto,
  UnlockKey,
} from "./types";

/** Shown when closing, quitting or restarting waits for a keyboard write. */
export const WRITE_RUNNING_TEXT = "Wait until the write to the keyboard finishes";

export const SECTION_NAMES: Record<ApplySection, string> = {
  keymap: "Keymap",
  combos: "Combos",
  "tap-dance": "Tap dance",
  "key-overrides": "Key overrides",
  "alt-repeat-keys": "Alt repeat keys",
  settings: "QMK settings",
  encoders: "Encoders",
  "layout-options": "Layout options",
  macros: "Macros",
};

/**
 * The listed keyboard to use: the one at `path`, else the only one with `uid`
 * (macOS gives a replugged keyboard a new path). Null when neither is listed.
 */
export function findKeyboard(devices: DeviceDto[], path: string, uid: string | null): DeviceDto | null {
  const atPath = devices.find((d) => d.path === path);
  if (atPath) return atPath;
  const same = uid === null ? [] : devices.filter((d) => d.uid === uid);
  return same.length === 1 ? same[0]! : null;
}

/** An invoke rejection as an ApplyError; anything else is a device error. */
export function asApplyError(e: unknown): ApplyError {
  if (e && typeof e === "object" && "kind" in e && "message" in e) {
    const x = e as Partial<ApplyError>;
    return {
      kind: x.kind as ApplyErrorKind,
      message: String(x.message),
      counts: x.counts ?? null,
      journal: x.journal ?? null,
    };
  }
  return { kind: "device", message: errorText(e), counts: null, journal: null };
}

/** The heading of a refusal or failure. */
export function refusalTitle(kind: ApplyErrorKind): string {
  switch (kind) {
    case "exclusive_access":
      return "Another program holds the keyboard";
    case "unlocked":
      return "The keyboard is unlocked";
    case "other_keyboard":
      return "This layout is for another keyboard";
    case "incompatible":
      return "This layout does not fit the keyboard";
    case "device":
      return "The keyboard is not available";
    case "read":
      return "Reading the keyboard failed";
    case "refused":
      return "vile cannot write this plan";
    case "changed":
      return "The keyboard or the layout changed since the review";
    case "noop":
      return "Nothing to write";
    case "unlock_timed_out":
      return "The unlock timed out";
    case "unlock_failed":
      return "The unlock did not complete";
    case "journal":
      return "The recovery journal could not be written";
    case "lock_failed":
      return "The keyboard did not lock again";
    case "not_synchronized":
      return "The keyboard does not hold the plan";
  }
}

/** What to do next, in one sentence; empty when the message says it. */
export function recoveryStep(kind: ApplyErrorKind): string {
  switch (kind) {
    case "exclusive_access":
      return "Quit Vial and any other keyboard tool, then review again.";
    case "unlocked":
      return "Vial leaves the keyboard unlocked after it writes a firmware key. Unplug it, plug it back in, then review again.";
    case "other_keyboard":
      return "Choose the keyboard this layout was read from.";
    case "changed":
      return "Review again: vile plans against what the keyboard holds now.";
    case "unlock_timed_out":
      return "Unplug the keyboard and plug it back in before anything else: until then it skips every write and configuration read. Then review again.";
    case "unlock_failed":
      return "Unplug the keyboard and plug it back in, then review again.";
    case "lock_failed":
      return "Unplug the keyboard and plug it back in before anything else. Keep the journal.";
    case "not_synchronized":
      return "Do not retry. Compare with the keyboard to see what it holds; the journal keeps the backup it held before.";
    default:
      return "";
  }
}

/** True when reviewing again is the way forward. */
export function canReviewAgain(kind: ApplyErrorKind): boolean {
  return [
    "exclusive_access",
    "unlocked",
    "changed",
    "device",
    "read",
    "unlock_timed_out",
    "unlock_failed",
  ].includes(kind);
}

/** The run as the sheet shows it, folded from progress events. */
export interface ApplyRun {
  journal: string | null;
  hold: { keys: UnlockKey[]; text: string; timeoutS: number } | null;
  /** Polls left; equals `max` before the count starts and after a release. */
  counter: number;
  max: number;
  /** The keys were let go before the keyboard unlocked. */
  released: boolean;
  unlocked: boolean;
  verified: string[];
  total: number;
  locked: { error: string | null } | null;
  reading: boolean;
}

export function newRun(total: number): ApplyRun {
  return {
    journal: null,
    hold: null,
    counter: 0,
    max: 0,
    released: false,
    unlocked: false,
    verified: [],
    total,
    locked: null,
    reading: false,
  };
}

export function foldProgress(run: ApplyRun, event: ApplyProgress): ApplyRun {
  switch (event.event) {
    case "scope":
      return run;
    case "journal":
      return { ...run, journal: event.dir };
    case "hold":
      return { ...run, hold: { keys: event.keys, text: event.text, timeoutS: event.timeoutS } };
    case "poll":
      return {
        ...run,
        released: event.counter === event.max && run.max > 0 && run.counter < event.max,
        counter: event.counter,
        max: event.max,
      };
    case "unlocked":
      return { ...run, unlocked: true, released: false };
    case "verified":
      return { ...run, verified: [...run.verified, event.field], total: event.total };
    case "locked":
      return { ...run, locked: { error: event.error } };
    case "reading":
      return { ...run, reading: true };
  }
}

/** Unlock progress from 0 to 1. */
export function unlockFraction(run: ApplyRun): number {
  if (run.unlocked) return 1;
  if (!run.max) return 0;
  return (run.max - run.counter) / run.max;
}

/** Changes grouped by section, in the order the review lists sections. */
export function changesBySection(
  changes: ApplyChange[],
): { section: ApplySection | null; changes: ApplyChange[] }[] {
  const groups: { section: ApplySection | null; changes: ApplyChange[] }[] = [];
  for (const change of changes) {
    let group = groups.find((g) => g.section === change.section);
    if (!group) groups.push((group = { section: change.section, changes: [] }));
    group.changes.push(change);
  }
  return groups;
}
