// Mirrors crates/vile-session/src/dto.rs. Keep the two files in sync.

export type DiffBase = "disk" | "git" | "device";

export type KeyKind =
  | "no"
  | "trns"
  | "basic"
  | "modifier"
  | "mouse"
  | "media"
  | "mods"
  | "modTap"
  | "layerTap"
  | "layerMod"
  | "layer"
  | "oneShotMod"
  | "tapDance"
  | "macro"
  | "user"
  | "other";

export interface BoardKeyDto {
  id: string;
  row: number;
  col: number;
  x: number;
  y: number;
  w: number;
  h: number;
  name?: string | null;
  r?: number;
  rx?: number;
  ry?: number;
  secondary?: { x: number; y: number; w: number; h: number } | null;
}

export interface BoardDto {
  canMirror?: boolean;
  /** Null when matrix geometry cannot confirm installed knobs. */
  encoderIndices?: number[] | null;
  id: string;
  name: string;
  keys: BoardKeyDto[];
}

export interface KeyCellDto {
  id: string;
  wire: string;
  label: string;
  kind: KeyKind;
  changed: boolean;
  path: string;
  code: number;
  description: string;
  tooltip: string;
  previous: string;
}

export interface DiffLineDto {
  section: string;
  line: string;
  layer: number | null;
  keyId: string | null;
  index: number | null;
  field: string | null;
  old: string;
  new: string;
  oldDescription: string;
  newDescription: string;
}

export interface ComboDto {
  index: number;
  keys: string[];
  output: string;
  outputLabel: string;
}

export type MacroActionKind = "tap" | "down" | "up" | "text" | "delay";

export interface MacroActionDto {
  kind: MacroActionKind;
  keys: string[];
  text: string;
  delay: number;
}

export interface MacroDto {
  index: number;
  actions: MacroActionDto[];
}

export interface TapDanceDto {
  index: number;
  onTap: string;
  onHold: string;
  onDoubleTap: string;
  onTapHold: string;
  tappingTerm: number;
}

export interface KeyOverrideDto {
  index: number;
  trigger: string;
  replacement: string;
  layers: number;
  triggerMods: number;
  negativeModMask: number;
  suppressedMods: number;
  options: number;
}

export interface AltRepeatDto {
  index: number;
  keycode: string;
  altKeycode: string;
  allowedMods: number;
  options: number;
}

/** uid is a string on purpose: it exceeds 2^53 and must never become a JS number. */
export type HoldBehavior =
  { kind: "none" } | { kind: "mod"; mods: number } | { kind: "layer"; layer: number };
export type LayerOp = "MO" | "TO" | "TG" | "TT" | "OSL" | "DF" | "PDF";
export type KeyParts =
  | { kind: "tap"; base: number; wrapMods: number; hold: HoldBehavior }
  | { kind: "layer"; op: "Mo" | "To" | "Tg" | "Tt" | "Osl" | "Df" | "Pdf"; layer: number }
  | { kind: "oneShot"; mods: number }
  | { kind: "layerMod"; layer: number; mods: number }
  | { kind: "raw"; code: number };
export interface KeyPartsPatch {
  base?: number;
  wrapMods?: number;
  hold?: HoldBehavior;
  layer?: number;
  mods?: number;
}
export interface KeycodeView {
  code: number;
  wire: string;
  label: string;
  description: string;
  tooltip: string;
  category: string;
  parts: KeyParts;
}
export interface Names {
  layers: Record<string, string>;
  macros: Record<string, string>;
  combos: Record<string, string>;
}
export interface MacroUsage {
  bytes: number;
  actionBytes: number[];
}
export interface BaselineDto {
  /** Keycode fields whose baseline value differs, by path ("layout[0][1][2]", "combo[3][4]"). */
  keycodes: Record<string, KeycodeView>;
  combos: ComboDto[];
  macros: MacroDto[];
  tapDances: TapDanceDto[];
  keyOverrides: KeyOverrideDto[];
  altRepeatKeys: AltRepeatDto[];
  /** Names as last saved; names are always compared with the last save. */
  names: Names;
}
/** One key position: its layer and board key id. */
export interface KeyAtDto {
  layer: number;
  keyId: string;
}

/** One change as a user-level action. `value` is a keycode wire name; `feature` is a slot family. */
export type SlotKind = "combo" | "macro" | "tapDance" | "keyOverride" | "altRepeat";

/** Where a keycode sits. `key` names the board key; `slot` names a field of a feature slot. */
export type PlaceDto =
  | { kind: "key"; layer: number; keyId: string }
  | { kind: "knob"; layer: number; knob: number; clockwise: boolean }
  | { kind: "slot"; feature: SlotKind; index: number; field: string };

export interface SlotUseDto {
  feature: SlotKind;
  index: number;
  path: string;
  place: PlaceDto;
}

/** What copy or cut last put on the clipboard. */
export interface ClipboardDto {
  kind: "keys" | "layer" | "feature";
  feature: SlotKind | null;
  count: number;
}

export type IntentDto =
  | { kind: "layersReordered"; order: number[]; renumbered: boolean }
  | { kind: "layerFilled"; layer: number; value: string; keys: number }
  | { kind: "layerCopied"; from: number; to: number; keys: number }
  | { kind: "keysSwapped"; a: KeyAtDto; b: KeyAtDto }
  | { kind: "keyMoved"; from: KeyAtDto; to: KeyAtDto }
  | { kind: "keysFilled"; layer: number; value: string; keys: string[] }
  | { kind: "slotsSwapped"; feature: string; a: number; b: number; renumbered: boolean }
  | { kind: "slotCopied"; feature: string; from: number; to: number };

/** The changes explained as intents, with what the intents leave unexplained. */
export interface StoryDto {
  intents: IntentDto[];
  /** Changes the intents do not explain, compared with the reference after the intents. */
  rest: DiffLineDto[];
  /** Baseline values of that reference, for the rest rows. */
  reference: BaselineDto;
}

export interface ViewModel {
  revision: number;
  names: Names;
  keycodes: Record<string, KeycodeView>;
  pendingDiff: DiffLineDto[];
  macroBytes: number;
  macroCapacity: number | null;
  geometrySource: "matrix" | "cache" | "device";
  path: string | null;
  uid: string;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  layerCount: number;
  board: BoardDto | null;
  layers: KeyCellDto[][];
  diff: DiffLineDto[];
  diffBase: DiffBase;
  baseline: BaselineDto;
  /** The changes as intents, or null when there is none. */
  story: StoryDto | null;
  warnings: string[];
  combos: ComboDto[];
  macros: MacroDto[];
  tapDances: TapDanceDto[];
  keyOverrides: KeyOverrideDto[];
  altRepeatKeys: AltRepeatDto[];
  /** Every keycode that plays an existing macro or tap dance. */
  slotUses: SlotUseDto[];
  clipboard: ClipboardDto | null;
  /** The last read of this document's keyboard, or null. */
  keyboard: KeyboardDto | null;
}

export interface SearchHitDto {
  pickerLabel: string;
  summary: string;
  pickerGroup: string;
  code: number | null;
  description: string;
  category: string;
  name: string;
  insert: string;
  complete: boolean;
  label: string;
  group: string;
  matched: string;
}

export interface KeyRefDto {
  layer: number;
  key: string;
}

export type MirrorModeDto = "swap" | "leftToRight" | "rightToLeft";

export type OpDto =
  | { type: "patchFields"; paths: string[]; patch: KeyPartsPatch }
  | { type: "replaceFields"; paths: string[]; keycode: string }
  | { type: "rename"; kind: "layer" | "macro" | "combo"; index: number; name: string }
  | { type: "setKeys"; layer: number; keys: string[]; keycode: string }
  | { type: "clearKeys"; layer: number; keys: string[] }
  | { type: "transparentKeys"; layer: number; keys: string[] }
  | { type: "copyKeys"; layer: number; keys: string[] }
  | { type: "pasteKeys"; layer: number; keys: string[] }
  | { type: "swapKeys"; a: KeyRefDto[]; b: KeyRefDto[] }
  | { type: "clearLayer"; layer: number; transparent: boolean }
  | { type: "copyLayer"; layer: number }
  | { type: "pasteLayer"; layer: number }
  | { type: "copyFeatureSlots"; kind: SlotKind; indices: number[] }
  | { type: "cutFeatureSlots"; kind: SlotKind; indices: number[] }
  | { type: "pasteFeatureSlots"; kind: SlotKind; indices: number[] }
  | { type: "copyFeatureSlotsTo"; kind: SlotKind; from: number[]; to: number[] }
  | { type: "clearFeatureSlots"; kind: SlotKind; indices: number[] }
  | { type: "setFeatureSlotsEnabled"; kind: SlotKind; indices: number[]; enabled: boolean }
  | { type: "swapFeatureSlots"; kind: SlotKind; a: number; b: number }
  | { type: "swapLayers"; a: number; b: number }
  | { type: "moveLayer"; from: number; to: number }
  | { type: "mirrorLayer"; layer: number; mode: MirrorModeDto }
  | { type: "setCombo"; index: number; keys: string[]; output: string }
  | { type: "setMacro"; index: number; actions: MacroActionDto[] }
  | {
      type: "setTapDance";
      index: number;
      onTap: string;
      onHold: string;
      onDoubleTap: string;
      onTapHold: string;
      tappingTerm: number;
    }
  | {
      type: "setKeyOverride";
      index: number;
      trigger: string;
      replacement: string;
      layers: number;
      triggerMods: number;
      negativeModMask: number;
      suppressedMods: number;
      options: number;
    }
  | {
      type: "setAltRepeat";
      index: number;
      keycode: string;
      altKeycode: string;
      allowedMods: number;
      options: number;
    };

/** One Vial interface, as `list_devices` reports it (`DeviceDto` in dto.rs). */
export interface DeviceDto {
  /** Pass back to read this keyboard. */
  path: string;
  vendorId: number;
  productId: number;
  product: string | null;
  serial: string | null;
  uid: string | null;
  vialProtocol: number | null;
  /** Why the interface cannot be read, or null. */
  error: string | null;
}

/** One write's journal folder, as `list_journals` reports it (`JournalDto` in main.rs). */
export interface JournalDto {
  /** The folder name, `apply-<ms>` or `apply-<ms>-<n>`. Pass back to `trash_journals`. */
  name: string;
  createdMs: number;
  product: string;
  uid: string;
  /** Changes in the plan. */
  steps: number;
  /** False for an interrupted write, which may be needed to restore the keyboard. */
  finished: boolean;
  bytes: number;
  /** False when `plan.json` could not be read. */
  readable: boolean;
}

/** What was read from the keyboard (`KeyboardDto` in dto.rs). */
export interface KeyboardDto {
  product: string | null;
  path: string;
  uid: string;
  readAtMs: number;
  durationMs: number;
  /** Requests sent, the listing included; every one was a read. */
  requests: number;
  definitionDigest: string;
}

/** A section the shared apply flow can write (`vile_apply::Section`). */
export type ApplySection =
  | "keymap"
  | "combos"
  | "tap-dance"
  | "key-overrides"
  | "alt-repeat-keys"
  | "settings"
  | "encoders"
  | "layout-options"
  | "macros";

/** Why an apply stopped (`vile_apply::ErrorKind`). */
export type ApplyErrorKind =
  | "exclusive_access"
  | "unlocked"
  | "other_keyboard"
  | "incompatible"
  | "device"
  | "read"
  | "refused"
  | "changed"
  | "noop"
  | "unlock_timed_out"
  | "unlock_failed"
  | "journal"
  | "lock_failed"
  | "not_synchronized";

export interface ApplyCounts {
  reads: number;
  writes: number;
  unlocks: number;
}

/** A refusal or failure, with the CLI's message word for word (`vile_apply::ApplyError`). */
export interface ApplyError {
  kind: ApplyErrorKind;
  message: string;
  counts: ApplyCounts | null;
  journal: string | null;
}

export interface UnlockKey {
  row: number;
  col: number;
  /** `r0c0 (KC_TAB on layer 0)`. */
  label: string;
}

export interface ApplyChange {
  field: string;
  section: ApplySection | null;
  from: string;
  to: string;
  keycode: boolean;
  /** Writes or overwrites a firmware or reset keycode. */
  unlock: boolean;
}

export interface UnlockNote {
  steps: string[];
  keys: UnlockKey[];
  keysText: string;
  seconds: number;
  timeoutS: number;
}

/** The plan to approve (`vile_apply::Review`). */
export interface ApplyReview {
  device: { path: string; product: string | null };
  summary: string;
  changes: ApplyChange[];
  sections: { section: ApplySection; changes: number }[];
  noop: boolean;
  conflicts: number;
  blocked: ApplyError | null;
  unlock: UnlockNote | null;
  digest: string;
  counts: ApplyCounts;
}

/** The result after the full read (`vile_apply::Verdict`). */
export interface ApplyVerdict {
  fields: { field: string; state: string }[];
  unplanned: string[];
  write: string[];
  relocked: boolean;
  lockError: string | null;
  synchronized: boolean;
  journal: string;
  counts: ApplyCounts;
}

/** One `apply-progress` event (`vile_apply::Progress`). */
export type ApplyProgress =
  | { event: "scope"; chosen: ApplySection[]; skipped: string[] }
  | { event: "journal"; dir: string }
  | { event: "hold"; keys: UnlockKey[]; text: string; timeoutS: number }
  | { event: "poll"; counter: number; max: number }
  | { event: "unlocked" }
  | { event: "verified"; index: number; total: number; field: string }
  | { event: "locked"; error: string | null }
  | { event: "reading" };
