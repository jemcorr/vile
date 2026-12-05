# Vial protocol 6 read commands

This note records the request and reply layout of every command that the
read-only snapshot engine (milestone M1a) sends. Each layout comes from the
pinned upstream source, not from memory or from the roadmap's ID table. The
packet vector tests in `crates/vile-device/tests/packet_vectors.rs` encode the
same layouts.

## Pinned upstream

| Repository | Revision | Files read |
| --- | --- | --- |
| `vial-kb/vial-qmk`, branch `vial` | `dd43959ae5c08d8a28d38a1acf7b04e86b14a344` | `quantum/via.h`, `quantum/via.c`, `quantum/vial.h`, `quantum/vial.c`, `quantum/dynamic_keymap.h`, `quantum/dynamic_keymap.c`, `quantum/nvm/eeprom/nvm_dynamic_keymap.c`, `quantum/qmk_settings.h`, `quantum/qmk_settings.c`, `builddefs/build_vial.mk` |
| `vial-kb/vial-gui`, branch `main` | `aef8222a2d0429a183b2ed692d5f9efcfd383f08` | `src/main/python/protocol/*.py`, `src/main/python/macro/macro_action.py`, `src/main/python/editor/qmk_settings.py`, `src/main/resources/base/qmk_settings.json` |

The same revisions are constants in `crates/vile-device/src/protocol.rs`.
Both projects are GPL-2.0-or-later. Vile does not copy their code. The codecs
are re-derived from the cited lines.

## Framing

Every exchange is one 32-byte HID output report and one 32-byte input report.
Over hidapi the output report is prefixed with report ID `0x00`, so 33 bytes
are written. The firmware handles the buffer in place and sends the same
buffer back (`via.c` 211-467, final `raw_hid_send` at 466). Unless a command
overwrites a byte, the reply byte equals the request byte.

Consequences:

- VIA commands (first byte not `0xFE`) keep byte 0 as the command ID. A
  disabled VIA command sets byte 0 to `id_unhandled` (`0xFF`) (`via.c` 199-202,
  328, 350, 373, 457).
- While an unlock is in progress, every command except the Vial identity,
  size, definition, unlock-status, unlock-start and unlock-poll commands is
  skipped and echoed unchanged (`via.c` 215-223). A skipped VIA read returns
  the request's own zero bytes, which look like a valid zero value. The reader
  therefore checks the unlock status first and refuses to read while an
  unlock is in progress.
- Vial sub-commands that are compiled out (`#ifdef` in `vial.c`) fall through
  `vial_handle_cmd` without touching the buffer, so the reply is an echo of
  the request (`vial.c` 92, 327).
- All Vial packets must be exactly 32 bytes; other lengths are ignored
  (`vial.c` 88-89).

Multi-byte order differs by command. VIA fields are big-endian. Vial fields are
little-endian, except the encoder keycodes, which are big-endian. Structures
copied with `memcpy` (dynamic entries, setting values) use the MCU's native
order, which is little-endian on every supported MCU (AVR, ARM, RISC-V); the
GUI unpacks them with `<` formats.

## Commands

Request bytes are the 32-byte payload without the report ID. Unlisted request
bytes are zero. `r[i]` is reply byte `i`.

### VIA

| Command | Request | Reply | Firmware | GUI |
| --- | --- | --- | --- | --- |
| `id_get_protocol_version` | `01` | `r[0]=01`, `r[1..3]` protocol, big-endian. Vial firmware reports `0x0009`. | `via.h` 42, 55; `via.c` 227-231 | `keyboard_comm.py` 107-108 |
| `id_get_keyboard_value` / `id_layout_options` | `02 02` | `r[0]=02`, `r[1]=02`, `r[2..6]` options, big-endian u32 | `via.h` 56, 83; `via.c` 232-233, 242-249 | `keyboard_comm.py` 225-228 (only when the definition has `layouts.labels`) |
| `id_dynamic_keymap_get_layer_count` | `11` | `r[0]=11`, `r[1]` layer count | `via.h` 74; `via.c` 416-419; `dynamic_keymap.c` 44-46 | `keyboard_comm.py` 104 |
| `id_dynamic_keymap_get_buffer` | `12 off_hi off_lo size`, `size <= 28` | `r[0..4]` echo, `r[4..4+size]` keymap bytes. A size above 28 leaves the data bytes unchanged. | `via.h` 75; `via.c` 420-426; `nvm_dynamic_keymap.c` 166-180 (bytes past the keymap read as `00`) | `keyboard_comm.py` 199-206; `constants.py` 55 (`BUFFER_FETCH_CHUNK = 28`) |
| `id_dynamic_keymap_macro_get_count` | `0C` | `r[0]=0C`, `r[1]` macro count | `via.h` 69; `via.c` 383-386 | `macro.py` 142-143 |
| `id_dynamic_keymap_macro_get_buffer_size` | `0D` | `r[0]=0D`, `r[1..3]` size, big-endian | `via.h` 70; `via.c` 387-392 | `macro.py` 144-145 |
| `id_dynamic_keymap_macro_get_buffer` | `0E off_hi off_lo size`, `size <= 28` | `r[0..4]` echo, `r[4..4+size]` macro bytes (past the end read as `00`) | `via.h` 71; `via.c` 393-399; `nvm_dynamic_keymap.c` 245-257 | `macro.py` 152-155 |

The keymap buffer is `layers × rows × cols` big-endian u16 keycodes, ordered
layer, row, column (`nvm_dynamic_keymap.c` 125, 128-133;
`keyboard_comm.py` 201, 214-215).

### Vial (prefix `0xFE`)

| Command | Request | Reply | Firmware | GUI |
| --- | --- | --- | --- | --- |
| `vial_get_keyboard_id` | `FE 00` | Buffer cleared to zero. `r[0..4]` Vial protocol, little-endian u32 (6). `r[4..12]` UID, 8 bytes, read as little-endian u64. `r[12]=1` when VialRGB is compiled in. No echo. | `vial.h` 25, 37; `vial.c` 94-107 | `keyboard_comm.py` 125-126 |
| `vial_get_size` | `FE 01` | `r[0..4]` compressed definition size, little-endian u32; the rest echoes the request | `vial.h` 38; `vial.c` 109-116 | `keyboard_comm.py` 129-130 |
| `vial_get_def` | `FE 02 page_lo page_hi`; the GUI sends a 4-byte little-endian block number, of which the firmware reads 2 bytes | `r[0..n]` definition bytes from `page × 32`; `n = 32` except on the last page. A page past the end leaves the buffer unchanged. | `vial.h` 39; `vial.c` 118-128 | `keyboard_comm.py` 133-142 |
| `vial_get_encoder` | `FE 03 layer index` | `r[0..2]` keycode for direction 0 (counter-clockwise), `r[2..4]` keycode for direction 1 (clockwise), both big-endian. Compiled only with `ENCODER_MAP_ENABLE`; otherwise an echo. | `vial.h` 40; `vial.c` 129-140; `dynamic_keymap.c` 57-59; `nvm_dynamic_keymap.c` 147-155 | `keyboard_comm.py` 218-223 (`encoder_layout[(layer, idx, 0)] = r[0..2]`) |
| `vial_get_unlock_status` | `FE 05` | Buffer set to `FF`. `r[0]` unlocked (0 or 1), `r[1]` unlock in progress (0 or 1), then up to 15 `(row, col)` pairs of unlock keys (`FF FF` when unused). With `VIAL_INSECURE` only `r[0..2]` change. | `vial.h` 42; `vial.c` 146-161 | `keyboard_comm.py` 452-483 |
| `vial_qmk_settings_query` | `FE 09 gt_lo gt_hi` | Buffer set to `FF`, then up to 16 little-endian u16 setting IDs greater than `gt`, in table order. `FFFF` marks the end. Without `QMK_SETTINGS` the whole buffer is `FF`. | `vial.h` 46; `vial.c` 200-208; `qmk_settings.c` 230-247 | `keyboard_comm.py` 292-300 (repeat with the largest ID seen until it is `FFFF`) |
| `vial_qmk_settings_get` | `FE 0A id_lo id_hi` | `r[0]` status (0 success, `FF` unknown ID). On success `r[1..]` holds the value, little-endian, of the setting's storage width. Without `QMK_SETTINGS` the command is an echo (`r[0]=FE`). | `vial.h` 47; `vial.c` 210-215; `qmk_settings.c` 95-111, 131-150, 257-267 | `keyboard_comm.py` 302-311; `editor/qmk_settings.py` 262-269 |
| `vial_dynamic_entry_op` / `get_number_of_entries` | `FE 0D 00` | Buffer cleared to zero. `r[0]` tap dances, `r[1]` combos, `r[2]` key overrides, `r[3]` alt repeat keys. `r[31]` feature bits: bit 0 Caps Word, bit 1 Layer Lock. A disabled feature reports 0. | `vial.h` 50, 54; `vial.c` 227-246, entry counts `vial.h` 78-222 | `dynamic.py` 23-37 |
| `tap_dance_get` | `FE 0D 01 index` | `r[0]` status (0 success, `FF` index out of range). `r[1..11]` `{on_tap, on_hold, on_double_tap, on_tap_hold, custom_tapping_term}`, five little-endian u16. Compiled out (echo) when tap dance is disabled. | `vial.h` 55, 93-100; `vial.c` 248-254; `nvm_dynamic_keymap.c` 303-310 | `base_protocol.py` 16-27; `tap_dance.py` 13-19 |
| `combo_get` | `FE 0D 03 index` | `r[0]` status. `r[1..11]` `{input[4], output}`, five little-endian u16 | `vial.h` 57, 123-127; `vial.c` 269-275 | `combo.py` 13-19 |
| `key_override_get` | `FE 0D 05 index` | `r[0]` status. `r[1..11]` `trigger` u16, `replacement` u16, `layers` u16 (little-endian), then `trigger_mods`, `negative_mod_mask`, `suppressed_mods`, `options` bytes | `vial.h` 59, 161-180; `vial.c` 287-293 | `key_override.py` 85-91 |
| `alt_repeat_key_get` | `FE 0D 07 index` | `r[0]` status. `r[1..7]` `keycode` u16, `alt_keycode` u16 (little-endian), `allowed_mods`, `options` | `vial.h` 61, 204-217; `vial.c` 305-311 | `alt_repeat_key.py` 72-78 |

### Setting widths

`vial_qmk_settings_get` returns the setting's storage bytes. The GUI decodes
the first `width` bytes, where `width` comes from `qmk_settings.json` and
defaults to 1 for booleans (`editor/qmk_settings.py` 262-269). At the pinned
revisions:

| QSID | Width | Firmware field (`qmk_settings.c` 46-75, `qmk_settings.h` 104-128) |
| --- | --- | --- |
| 1 | 1 | `grave_esc_override` |
| 2 | 2 | `combo_term` |
| 3 | 1 | `auto_shift` |
| 4 | 2 | `auto_shift_timeout` |
| 5 | 1 | `osk_tap_toggle` |
| 6 | 2 | `osk_timeout` |
| 7 | 2 | `tapping_term` |
| 9 to 17 | 2 | mouse key settings, only with `MOUSEKEY_ENABLE` and without `MK_3_SPEED` |
| 18 | 2 | `tap_code_delay` |
| 19 | 2 | `tap_hold_caps_delay` |
| 20 | 1 | `tapping_toggle` |
| 21 | 4 | magic flags, assembled by `magic_settings_get` (`qmk_settings.c` 131-150) |
| 22, 23, 24, 26 | 1 | one bit of `tapping_v2`, returned as 0 or 1 |
| 25 | 2 | `quick_tap_term` |
| 27 | 2 | `flow_tap_term` |

QSID 8 appears in `qmk_settings.json` but not in the firmware table. An ID
the firmware reports and this table lacks is kept as opaque raw bytes and is
not written to an exported `.vil`, as the GUI skips it
(`keyboard_comm.py` 302-306).

## Macro buffer

The macro buffer holds `macro_count` NUL-terminated macros. The GUI reads the
whole buffer in 28-byte chunks, stops early once it has seen more NULs than
macros, splits on NUL and keeps the first `macro_count` parts, padding with
empty macros (`macro.py` 147-161). Vile reads the full buffer so that two
reads can be compared byte for byte, then applies the same split.

Protocol 6 macros decode with the version 2 rules (`macro.py` 54-135,
`macro_action.py` 7-15, 70-87, 145-149):

| Bytes | Action |
| --- | --- |
| `01 01 kc` | tap basic keycode `kc` |
| `01 02 kc` | press |
| `01 03 kc` | release |
| `01 04 lo hi` | delay of `(lo - 1) + (hi - 1) × 255` ms |
| `01 05 kc_lo kc_hi` | tap 16-bit keycode; a value above `FF00` means `(value & FF) << 8` |
| `01 06 kc_lo kc_hi` | press 16-bit keycode |
| `01 07 kc_lo kc_hi` | release 16-bit keycode |
| any other byte | one text character (`chr(byte)`) |

Consecutive taps, presses or releases of the same kind merge into one action,
as do consecutive text bytes. The GUI drops truncated sequences and skips two
bytes of an unknown `01 xx` sequence. Vile accepts a decoded macro only when
re-encoding it reproduces the raw bytes; otherwise the macro domain is marked
undecodable and its raw bytes are kept.

## Export shape

The GUI writes every section on export, even for disabled features
(`keyboard_comm.py` 369-407): `encoder_layout` has one list per layer with
`encoder_count` pairs (so `[]` per layer without encoders); `layout_options`
is `-1` when the definition has no `labels`; `tap_dance`, `combo`,
`key_override` and `alt_repeat_key` are `[]` when their count is 0; and
`settings` is `{}` when settings are unsupported. Positions that the
definition does not list are `-1` in `layout`. The definition's matrix
positions are the keys whose first legend contains a comma, plus decal keys
at `0,0`; encoder keys carry `e` in legend 4 (`keyboard_comm.py` 168-187).

Vile's export follows this shape and is the reference for the reduced
firmware gate (`crates/vile-device/tests/domains.rs`,
`reduced_firmware_exports_vial_empty_sections`). `settings` lists the IDs in
ascending order: the GUI fills a dict by iterating a Python set of small
integers, which iterates in ascending order, and the firmware reports IDs in
ascending order (`keyboard_comm.py` 292-311). A setting whose get fails is
left out. One case differs: with no macro slots the GUI writes `"macro": []`,
which vile's loader refuses because loading such a file in Vial erases every
macro; vile therefore refuses to export a keyboard with no macro slots.

## Excluded commands

The reader never builds these IDs: `id_set_keyboard_value` (`03`; its
`id_layout_options` form `03 02` is a write command),
`id_dynamic_keymap_get_keycode` and `set_keycode` (`04`, `05`; `05` is the
one write command, built only by `WriteRequest`, see below),
`id_dynamic_keymap_reset` (`06`), the lighting commands (`07`-`09`),
`id_eeprom_reset` (`0A`), `id_bootloader_jump` (`0B`),
`id_dynamic_keymap_macro_set_buffer` (`0F`, a write command),
`id_dynamic_keymap_macro_reset`
(`10`), `id_dynamic_keymap_set_buffer` (`13`), `id_get_keyboard_value` with
`id_switch_matrix_state` (`02 03`), and the Vial sub-commands
`vial_set_encoder` (`04`, a write command), `vial_unlock_start` (`06`), `vial_unlock_poll`
(`07`), `vial_lock` (`08`), `vial_qmk_settings_set` (`0B`),
`vial_qmk_settings_reset` (`0C`) and the dynamic-entry setters (`02`, `04`,
`06`, `08`). The unlock commands, the settings set and the entry setters
are write commands, built only by `WriteRequest` (below).

## Write commands

M3 adds `set_keycode`; M4 adds the dynamic-entry set, the QMK settings
set, the unlock commands, the encoder set, the layout options set and the
macro buffer set. They live in `crates/vile-device/src/write.rs`,
behind its own request type (`WriteRequest`), allowlist (`WRITE_COMMANDS`)
and transport trait (`WriteTransport`), apart from every read codec above.
The real HID transport implements `WriteTransport` only behind
`DeviceBackend::open_writer`, which only the CLI's writing commands
(`vile device write-key` and `vile device apply`) call; the
simulator and the test-only firmware harness implement it too. The packet vector tests in
`crates/vile-device/tests/write_vectors.rs` encode the layouts below. Same
pinned revision, `dd43959`.

### `id_dynamic_keymap_set_keycode` (`05`)

| Part | Layout | Source |
| --- | --- | --- |
| Command ID | `05` | `via.h` 59 |
| Request | `05 LL RR CC KH KL`, rest zero. `LL` layer, `RR` row, `CC` column, `KH KL` the keycode, big-endian. | `via.c` 302-305: `dynamic_keymap_set_keycode(command_data[0], command_data[1], command_data[2], (command_data[3] << 8) \| command_data[4])` |
| Storage | `dynamic_keymap_set_keycode` calls `nvm_dynamic_keymap_update_keycode` (`dynamic_keymap.c` 52-54), which returns without storing when `layer >= DYNAMIC_KEYMAP_LAYER_COUNT`, `row >= MATRIX_ROWS` or `column >= MATRIX_COLS`, and otherwise updates two big-endian bytes at `DYNAMIC_KEYMAP_EEPROM_ADDR + ((layer * MATRIX_ROWS + row) * MATRIX_COLS + column) * 2` (`nvm_dynamic_keymap.c` 124-126, 137-143). This is the offset `id_dynamic_keymap_get_buffer` reads. | |
| Reply | The request, unchanged. The handler writes nothing into the buffer, and `raw_hid_send` returns it (`via.c` 466). | |
| While an unlock is in progress | Skipped and echoed unchanged (`via.c` 215-223). | |

What the reply does not prove:

- An unchanged echo is also what a skipped command (unlock in progress) and
  an out-of-range address return. The echo shows only that the firmware
  received the packet. vile reads the key back with
  `id_dynamic_keymap_get_buffer` (`12`) after every write.
- No lock gate: the handler runs whether or not the keyboard is unlocked.
- No `QK_BOOT` firewall. `id_dynamic_keymap_set_buffer` (`13`) replaces
  `QK_BOOT` with `0xFFFF` while locked (`nvm_dynamic_keymap.c` 193-227), and
  the Vial encoder and tap-dance setters filter it (`vial.c` 80-84, 142,
  259-261). `set_keycode` stores any value. vile therefore refuses the
  firmware and reset group `0x7C00`-`0x7C03` (`QK_BOOTLOADER`, `QK_REBOOT`,
  `QK_DEBUG_TOGGLE`, `QK_CLEAR_EEPROM`, `keycodes.h` 700-703), as a new
  value and as a value it would overwrite, unless vile unlocked the
  keyboard itself (see "Unlock" below). Every other keycode is written as
  the number given.

Vector: layer 5, row 0, column 1, `KC_F24` (`0x0073`, `keycodes.h` 218):
request and reply `05 05 00 01 00 73`, then 26 zero bytes.

### `vial_dynamic_entry_op` set (`FE 0D 02`, `04`, `06`, `08`)

| Part | Layout | Source |
| --- | --- | --- |
| Command ID | `FE 0D`, then the sub-command: `02` tap dance, `04` combo, `06` key override, `08` alt repeat key | `vial.h` 50, 56-62 |
| Request | `FE 0D OP II` then the entry as stored, rest zero. `II` the index. Entries are little-endian C structs: tap dance `on_tap, on_hold, on_double_tap, on_tap_hold, custom_tapping_term` (10 bytes); combo `input[4], output` (10); key override `trigger, replacement, layers` then `trigger_mods, negative_mod_mask, suppressed_mods, options` (10); alt repeat key `keycode, alt_keycode` then `allowed_mods, options` (6). | `vial.c` 255-321 (`memcpy(&entry, &msg[4], sizeof(entry))`); `vial.h` 93-210 with `_Static_assert` sizes |
| Storage | `dynamic_keymap_set_*` returns -1 without storing for an index at or above the entry count, else writes the entry to its EEPROM block. | `nvm_dynamic_keymap.c` 313-384 |
| Reply | Byte 0 is the status: `00` stored, `FF` (-1) refused. The rest is the request, unchanged. | `vial.c` 263, 281, 299, 318 |
| Firewall | While locked, Vial replaces `QK_BOOT` with 0 in some fields only: every tap dance keycode, the combo output, the key override replacement, both alt repeat keycodes. | `vial.c` 80-84, 259-262, 280, 298, 316-317 |
| Feature off | The case is compiled out: the packet comes back unchanged, byte 0 `FE`. | `vial.c` 247, 268, 286, 304 |
| While an unlock is in progress | Skipped and echoed unchanged (byte 0 `FE`). | `via.c` 215-223 |

vile checks byte 0 (`00`) and the echo of bytes 1-31, then reads the entry
back with the matching get (`FE 0D 01/03/05/07`). Unless vile unlocked the
keyboard itself, it refuses the firmware and reset group `0x7C00`-`0x7C03`
in every keycode word of an entry (not the tapping term or the layer mask),
as a new value and as a value it would overwrite: Vial's firewall covers
only `QK_BOOT` and only some fields.

Vector: combo 4, `KC_F21 + KC_F22 -> KC_F23` (`keycodes.h` 215-217):
request `FE 0D 04 04 70 00 71 00 00 00 00 00 72 00`, reply the same with
byte 0 `00`.

### `vial_qmk_settings_set` (`FE 0B`)

| Part | Layout | Source |
| --- | --- | --- |
| Command ID | `FE 0B` | `vial.h` 48 |
| Request | `FE 0B QL QH` then the value at msg[4], little-endian, at the setting's width; rest zero. | `vial.c` 216-218 |
| Storage | The setting's `set` copies `sz` bytes into `QS` and saves it to EEPROM; a bit setting keeps bit 0 of the byte sent; the magic setting keeps bits 0-9 and calls `eeconfig_update_keymap`. An unknown QSID returns -1. | `qmk_settings.c` 112-175, 269-286 |
| Reply | Byte 0 is the status, `00` or `FF`; the rest is the request. | `vial.c` 218 |
| Without QMK settings | Compiled out: echoed unchanged, byte 0 `FE`. | `vial.c` 209 |

Types, from `protos[]` (`qmk_settings.c` 46-73) and `qmk_settings_t`
(`qmk_settings.h` 104-128). vile writes only these, and only values that
read back unchanged:

| QSID | Type | Values |
| --- | --- | --- |
| 1, 3, 5, 20 | `uint8_t` | 0-255 |
| 2, 4, 6, 7, 9-19, 25, 27 | `uint16_t` | 0-65535 |
| 22, 23, 24, 26 | one bit of `tapping_v2` | 0-1 |
| 21 | magic keymap flags | 0-1023 (bits 0-9) |

`vial_qmk_settings_reset` (`FE 0C`) stays excluded. vile reads each setting
back with `vial_qmk_settings_get` (`FE 0A`).

Vector: QSID 7 (tapping term) = 200: request `FE 0B 07 00 C8 00`, reply
`00 0B 07 00 C8 00`, then zero bytes.

### Unlock: `vial_unlock_start`, `vial_unlock_poll`, `vial_lock` (`FE 06`, `FE 07`, `FE 08`)

| Part | Layout | Source |
| --- | --- | --- |
| Command IDs | `FE 06` start, `FE 07` poll, `FE 08` lock; no argument, rest zero | `vial.h` 43-45 |
| Status | `vial_get_unlock_status` (`FE 05`, a read): byte 0 `vial_unlocked`, byte 1 `vial_unlock_in_progress`, then the combo as (row, col) pairs, the rest `FF` | `vial.c` 146-160 |
| Start | Sets `vial_unlock_in_progress = 1`, the counter to 50 and the timer to now. Does not check whether the keyboard is already unlocked. Reply: the request, unchanged. | `vial.c` 27, 162-167 |
| Poll | While in progress: if every combo key is held (`matrix_is_on`) and more than 100 ms passed since the timer, the timer restarts and the counter drops by one; at zero the unlock ends and `vial_unlocked = 1`. Any other poll resets the counter to 50, including one 100 ms or less after the last count. Reply: byte 0 `vial_unlocked`, byte 1 `vial_unlock_in_progress`, byte 2 the counter, the rest the request (zero). | `vial.c` 168-195 |
| Lock | `vial_unlocked = 0`. Reply: the request, unchanged. It does not end an unlock in progress. | `vial.c` 196-201 |
| While an unlock is in progress | Only `FE 00`, `01`, `02`, `05`, `06`, `07` run; every other command, `FE 08` included, is skipped and echoed. Nothing but a successful poll or a reboot ends the unlock. | `via.c` 215-223 |
| Unlocked | Admits `QK_BOOT` through the firewall, `id_dynamic_keymap_macro_set_buffer`, `id_bootloader_jump` and the matrix-state read. | `vial.c` 80-84; `via.c` 250-255, 401-405, 434-440 |

vile's flow (`crates/vile-device/src/unlock.rs`): read the status; refuse
a keyboard already unlocked or with an unlock in progress (vile uses only an
unlock it made); report the keys to hold; start; poll every 150 ms until the
poll reports the keyboard unlocked (then read the status again: unlocked,
not in progress), the poll reports no unlock in progress (a reboot or
replug), or 30 s pass. The lock reads the status first and sends `FE 08`
only when no unlock is in progress, then reads the status again, which must
show the keyboard locked. A timed-out unlock cannot be ended by any command:
the keyboard stays locked but skips writes and configuration reads until it
is replugged.

Only a successful run of this flow returns the proof (`Unlocked`) that
`WriteRequest::set_key_unlocked` and `set_entry_unlocked` require; the
plain constructors and `decode` still refuse the firmware group, so no other
path builds such a write. The simulator and the harness accept those
payloads, as the firmware does (`write::receive`).

Vectors: `FE 06`, `FE 07`, `FE 08`, each then 30 zero bytes. Poll reply
during an unlock with 49 counts left: `00 01 31`, then 29 zero bytes.

### `vial_set_encoder` (`FE 04`)

| Part | Layout | Source |
| --- | --- | --- |
| Command ID | `FE 04` | `vial.h` 41 |
| Request | `FE 04 LL II DD KH KL`, rest zero. `LL` layer, `II` encoder index, `DD` direction (`00` counter-clockwise, `01` clockwise), `KH KL` the keycode, big-endian. | `vial.c` 141-143 |
| Firewall | While locked, `vial_keycode_firewall` replaces `QK_BOOT` with 0 before storing. | `vial.c` 80-84, 142 |
| Storage | `dynamic_keymap_set_encoder` ignores a layer or index out of range; it stores clockwise at offset 0 and counter-clockwise at offset 2 of the encoder's 4-byte cell. | `nvm_dynamic_keymap.c` 146-165 |
| Reply | The request, unchanged. | `via.c` 466 |
| While an unlock is in progress | Skipped and echoed. | `via.c` 215-223 |

vile reads each direction back with `vial_get_encoder` (`FE 03`), whose reply
holds counter-clockwise first. Unless vile unlocked the keyboard itself, it
refuses the firmware and reset group `0x7C00`-`0x7C03` as a new value and as
a value it would overwrite, as for keys.

Vector: layer 2, encoder 3, clockwise, `KC_F24`: request and reply
`FE 04 02 03 01 00 73`, then 25 zero bytes.

### `id_set_keyboard_value` with `id_layout_options` (`03 02`)

| Part | Layout | Source |
| --- | --- | --- |
| Command ID | `03`, value ID `02` | `via.h` 57, 83 |
| Request | `03 02 V3 V2 V1 V0`, the 32-bit value big-endian, rest zero. | `via.c` 284-288 |
| Storage | `via_set_layout_options` stores `VIA_EEPROM_LAYOUT_OPTIONS_SIZE` bytes (default 1; crkbd does not set it), one byte at a time, least significant first. Bits above that width are dropped and read back as 0. | `via.h` 24-26; `via.c` 171-180 |
| Reply | The request, unchanged; `FF` in byte 0 (`id_unhandled`) for an unknown value ID. | `via.c` 466 |
| While an unlock is in progress | Skipped and echoed. | `via.c` 215-223 |

The store is not atomic: a reset between bytes of a multi-byte value leaves
it mixed. vile reads the value back with `id_get_keyboard_value` (`02 02`)
and refuses a value with bits beyond those the definition's layout labels
use.

Vector: `0x01020304`: request and reply `03 02 01 02 03 04`, then 26 zero
bytes.

### `id_dynamic_keymap_macro_set_buffer` (`0F`)

| Part | Layout | Source |
| --- | --- | --- |
| Command ID | `0F` | `via.h` 72 |
| Request | `0F OH OL NN` then `NN` bytes (at most 28), `OH OL` the offset, big-endian. | `via.c` 400-411 |
| Lock gate | Skipped while `!vial_unlocked`: the packet is echoed and nothing is stored. | `via.c` 402-404 |
| Storage | Bytes past the end of the buffer are dropped. | `nvm_dynamic_keymap.c` 259-268 |
| Validity byte | The buffer's last byte. While it is nonzero, no macro plays. | `dynamic_keymap.c` 250-256 |
| Reply | The request, unchanged. | `via.c` 466 |
| While an unlock is in progress | Skipped and echoed. | `via.c` 215-223 |

vile builds this command only with the proof of an unlock it made. A plan
rewrites the whole buffer as one field in one-packet steps
(`crates/vile-plan/src/macros.rs`): the validity byte to `FF` (unless it is
nonzero already), then each changed 28-byte window, then the validity byte to
its intended value. Every step is verified by a read of the whole buffer, so
a run cut off between the first and last step leaves the macros disabled.
Writing the same layout again clears the validity byte, and
`vile device restore --from JOURNAL` writes the journal's backup back the same
way. A document whose macros need more than `macro_buffer_size - 1`
bytes is refused before any write.

Vector: offset `0x062E`, 2 bytes `41 00`: request and reply
`0F 06 2E 02 41 00`, then 26 zero bytes.
