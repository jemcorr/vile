# Format and protocol inventory

What vile reads and writes today, and where it stops. Each limit below was
checked against the code or with `vile check` on a modified copy of
`tests/fixtures/corne.vil` (2026-12-03). This is a record of current
behavior, not a compatibility promise.

## `.vil` files

### Top-level keys

| Key | Required | How vile reads it |
| --- | --- | --- |
| `version` | yes | Unsigned integer. Any value loads; `2` loads like `1`. |
| `uid` | yes | Unsigned 64-bit integer. |
| `layout` | yes | Layers of matrix rows. Each cell is a keycode string or `-1` (no key at that position). A layer whose `-1` cells differ from layer 0 is refused. |
| `layout_options` | yes | Signed 64-bit integer, kept as given. |
| `macro` | yes | List of macro slots. An empty list is refused: Vial would erase every macro when it loads such a file. |
| `vial_protocol` | yes | Unsigned integer, not checked: `5`, `6` and `99` all load. |
| `via_protocol` | yes | Unsigned integer, not checked: `10` loads. |
| `encoder_layout` | no | Per layer, one `[counterclockwise, clockwise]` pair per encoder (`vial_get_encoder` answers clockwise = 0 first, vial-qmk `vial.c` 133, 136). |
| `tap_dance` | no | `[on_tap, on_hold, on_double_tap, on_tap_hold, tapping_term]`. |
| `combo` | no | Four trigger keys and one output. |
| `key_override` | no | Trigger, replacement, layer mask, trigger, negative and suppressed mod masks, options. |
| `alt_repeat_key` | no | Keycode, alternate keycode, allowed mods, options. |
| `settings` | no | QMK settings by QSID. A file without it loads. |

Any other top-level key is refused, so that a save cannot drop data vile does
not model. A file Vial writes with `lighting`, for example, does not load.

### Fidelity

- A load followed by a save writes the same bytes for every fixture.
  `vile check` prints `round trip: byte-identical`, or `saving will
  normalize this file` when it would not.
- A name vile writes differently (an alias, for example) loads with a
  warning that names the spelling it will save.
- Key order, macro slot count, UID and `-1` positions are kept.
- `-1` is a file-only marker. The keyboard stores `KC_TRNS` at matrix
  positions with no key, so a file and a read of the same keyboard differ
  there (see the roadmap's spike section).

### Keycodes

The table is `crates/vile-core/data/keycodes_v6.tsv`, from Vial's keycode set
for protocol 6. Covered groups: basic, shifted, ISO, boot, modifiers,
mod-tap and one-shot mods, quantum, backlight and RGB, media and mouse,
dynamic macros, and layer keys (`MO`, `TG`, `TO`, `TT`, `DF`, `OSL`, `LT`,
`LM`, `QK_LAYER_LOCK`, `FN_MO13`, `FN_MO23`). Composite forms (`LT1(KC_A)`,
`LSFT(KC_A)`, `M3`, `TD(2)`) are parsed and written in code.

| Input | Result |
| --- | --- |
| A name in the table | Loads and is written back by its Vial name. |
| A hex number with no name (`0x7103`) | Loads and is written back as lowercase hex without padding (`0x7103`). |
| A name outside the table (`MI_C`) | Refused: `unknown keycode`. |
| `USER00` to `USER15` | Loads as a user keycode. |
| `USER16` to `USER63` | Loads with a warning: Vial knows only `USER00` to `USER15`. |
| A layer, macro or tap dance index past the file's count | Loads with a warning. |
| Non-ASCII macro text | Loads with a warning: QMK types only ASCII. |

Families with no names in the table, so they appear as hex: MIDI (`MI_`),
sequencer (`SQ_`), joystick (`JS_`), programmable buttons (`PB_`), steno,
Unicode (`UC_`), haptic (`HF_`), auto shift (`AS_`), leader, the keyboard
range (`QK_KB_`) and dynamic tapping term (`DT_`). A definition's
`customKeycodes` labels are not read; user keycodes show as `USERnn`.

## Device reads

- Vial protocol 6 only. A keyboard that reports another version is listed
  with the reason and not read.
- Reads use only the requests in `vile_device::ReadRequest`. Writes, unlock
  and lock use only `vile_device::write::WriteRequest` (see "Write commands" in
  `docs/vial-protocol-6.md`). There is no reset, save or bootloader request in
  the code.
- Read domains: identity, definition, layer count, keymap, encoders, macro
  buffer, layout options, QMK settings, and the dynamic entries (tap dance,
  combo, key override, alt repeat key). Lighting is not read.
- A snapshot opens as a document only when both passes agree and every
  domain decoded or was reported unsupported.

## Not covered

- Other keyboards. Every fixture and the only hardware read is a Corne. No
  other board is available, so no non-Corne fixture exists.
- Vial protocols other than 6, and the VIA-only protocol.
- `lighting` and other sections Vial may write for keyboards with RGB or
  backlight settings.
- Files written by Vial versions that order keys differently or format
  numbers differently. Round-trip fidelity is checked only on the fixtures.
