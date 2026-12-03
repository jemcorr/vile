# Test fixtures

- `corne.vil`: a copy of `/Users/eduardocorrea/git/kb/config.vil`, the user's
  Corne v4.1 layout, taken when implementation started. Tests that use it only
  check properties that hold for any file Vial saved (byte-identical round trip,
  uid, shape, macro slots), so it may be refreshed with a newer copy.
- `corne_v32.vil`: `config.vil` at commit
  68884a21af18d55788c6afed058257bf346ddb18 of the kb repository ("config v32"),
  sha256 afd70085687d5f26b2cbb09e3633425772a25e5f2b5659dbb81641760deeb6c2.
  Tests assert concrete keys from this file. Never replace or edit it.

Both files are written by Vial (Python `json.dumps`) and must stay byte for
byte unchanged. Never write to the originals in /Users/eduardocorrea/git/kb.

## Pinned upstream for device codecs

Device read codecs and simulator behavior follow these revisions. The same
values are constants in `crates/vile-device/src/protocol.rs`, and
`docs/vial-protocol-6.md` cites the source lines for every command.

- `vial-kb/vial-qmk` branch `vial` at `dd43959ae5c08d8a28d38a1acf7b04e86b14a344`
- `vial-kb/vial-gui` branch `main` at `aef8222a2d0429a183b2ed692d5f9efcfd383f08`

Both are GPL-2.0-or-later. Record the source and license of every file copied
from them in this README when it is added.

## Simulator profiles

`crates/vile-sim/profiles/<name>/` holds a `vial.json` definition and a
`capacity.json` file. Every capacity value cites its source in the file's
`sources` object; values marked "Assumed" are not derived from a source.

- `corne-owner/vial.json`: the definition that Vile's Refresh definition read
  from the owner's Corne v4.1 (Vial-enabled `crkbd/rev4_1/standard`, RP2040)
  and cached on 2026-10-26, unchanged apart from JSON formatting. Definition
  digest `7851ada640ec48100cff6d877ad7fa6a020bb94f2ebf58e47bb82e2e7c5fdd47`.
  Its firmware is a custom QMK build whose keymap is not in vial-qmk; it
  derives from QMK's `keyboards/crkbd/rev4_1` (GPL-2.0-or-later). This profile
  is the one that matches `corne.vil` and `corne_v32.vil`.
- `crkbd-vial/vial.json`: `keyboards/crkbd/keymaps/vial/vial.json` from
  vial-qmk at `dd43959ae5c08d8a28d38a1acf7b04e86b14a344`, copied unchanged.
  vial-qmk is GPL-2.0-or-later. Its matrix is 8 × 6 with 4 layers, so it
  does not match the Corne fixtures, which use an 8 × 7 matrix and 10 layers.
- `crkbd-vial-reduced` reuses `crkbd-vial/vial.json`. It is a Vile-owned
  variant with tap dance and key overrides disabled as well, so combos, tap
  dance, key overrides, alt repeat keys and settings are all off.
