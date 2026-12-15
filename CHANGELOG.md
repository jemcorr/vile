# Changelog

## [0.10.0] - 2026-12-14

### Added

- Vim keys (View › Vim Keys, or the palette): `h j k l`, `gg`/`G`, `v`,
  `gt`/`gT`, `⌃w w`, `⌃d`/`⌃u`, `x`, `dd`, `yy`, `p`, `u`/`⌃r`, `i`, `c`,
  `:`, `/` and `?`. Off by default; text fields keep typing normally.
- Home and End jump to the first and last key on the board.

## [0.9.0] - 2026-12-13

### Changed

- Rewrote the desktop application in native Rust on GPUI (`vile-desktop`,
  `vile-ui`, `vile-app-core`), replacing Tauri, WebView, Svelte, and Node.
- Replaced browser-based PNG export with native `vile-export` rendering to
  **PNG**, **SVG**, and **PDF**.
- Replaced the Tauri updater plugin with a native minisign-verified updater in
  `vile-desktop` / `vile-app-core`.

## [0.8.0] - 2026-12-06

### Added

- ⌘⇧O (Ctrl+Shift+O) opens a layout from a connected keyboard.
- Macro and tap dance keys on the Keymap board show what they play: a short
  caption on the key, the full sequence on hover, and the slot's contents
  with an Edit button in the inspector.

## [0.7.0] - 2026-12-05

Writes to the keyboard are harder to break and easier to recover from.
Checked by tests; not yet exercised on hardware.

### Fixed

- Closing the window, quitting or restarting for an update waits while a
  write to the keyboard runs, instead of cutting it off.
- After a replug, Write to keyboard, Review again and the read after a write
  find the keyboard again by its UID instead of using its old connection.
- A macro write cut off before its last step left every macro disabled, and
  writing the same layout again changed nothing. Writing it again now clears
  the leftover byte, and reading such a keyboard warns about it.
- The macOS menu bar no longer runs commands behind an open sheet or dialog.
- Write errors and the journal sheet say what a journal holds instead of
  pointing to a runbook, the CLI or an undo the app does not have. A file
  changed on disk asks you to open it again.
- A write that stops on a journal error keeps what was sent and reports a
  failed relock first.
- The README and CLI help describe keyboard writes.

## [0.6.0] - 2026-12-04

vile can be driven from the keyboard: every area of the window, every list
and every menu is reachable without the mouse, and macOS gets a native menu
bar. Checked in the native macOS app; Windows and Linux are covered by tests
only.

### Added

- ⌃Tab and ⌃⇧Tab (Ctrl+Tab, Ctrl+Shift+Tab) move between areas of the
  window and return to the last focused control in each. Escape goes back to
  the board or slot list. ⌘1–⌘6 (Ctrl+1–Ctrl+6) switch workspace. Digits
  change layers only in Keymap.
- Layer tabs, the workspace switcher and the toolbar each take one Tab stop;
  arrow keys, Home and End move inside them. ⌘R (Ctrl+R) renames the layer,
  and ⌥Enter (Alt+Enter) opens a layer tab's menu.
- In the key inspector, arrow keys move between the Hold, Side, modifier and
  layer choices; Space or Enter applies one.
- Slot lists take one Tab stop. ⌥Enter (Alt+Enter) opens a slot's menu,
  Enter on the active slot moves into its editor, and ⌘A (Ctrl+A) selects every
  slot. "Swap with…" in the slot menu swaps two slots from the keyboard.
  Context menus move with the arrow keys.
- In the keycode picker, ↑ and ↓ move the highlight while browsing a category
  too, and Enter picks it. The category bar and the tile grid each take one Tab
  stop with arrow keys, and Escape in the grid goes back to the search field.
- ⌘A (Ctrl+A) selects every key on the layer, and ⌥Enter (Alt+Enter) opens a
  key's menu. In the feature editors, Enter on the active key field types a
  keycode and Delete clears it. Choosing combo triggers on the board starts
  with focus on a key, and Done or Escape returns to that combo's slot.
- ⌘F (Ctrl+F) opens the all-keycodes search, and Escape returns to where you
  were. The command palette gains commands for the Keymap panel, theme, board
  view, the inspector and going to a layer. It scrolls to the highlighted
  command, and a command that cannot run says why instead of closing.
- ⌘/ (Ctrl+/) or "Help: keyboard shortcuts" in the palette opens a sheet
  listing every shortcut for your platform, with a filter field. The palette
  footer shows how to open it.
- On macOS, vile has its own menu bar: File, Edit, View, Go, Window and Help
  list every command with its shortcut, and items that cannot run are
  greyed out.

### Changed

- Focus rings are drawn on the control's own border instead of as a second
  ring outside it (`c5308a5`).
- In windows narrower than 900 px, the workspace switcher keeps its content
  width instead of stretching across the window (`a29b345`).
- Pressing ⌘K, ⌘F, ⌘/ or ⌘R again closes the palette, keycode search,
  shortcut sheet or rename dialog it opened.

### Fixed

- Keys no longer edit the layout while a dialog is open, including while a
  write to the keyboard runs (`524bef7`).
- Focus stays in a dialog when the focused button disappears, and returns to
  the board when the control that opened the dialog is gone (`3d7f40e`).
- Enter on the "Swap with…" target swaps without opening "Type a keycode"
  (`a85d029`).
- A hidden toast's buttons are out of the Tab order (`e1f79c9`).
- ⇧⌘S (Ctrl+Shift+S) opens Save as instead of Save. On Windows and Linux,
  Ctrl+Y also redoes. Shortcuts with an extra Shift no longer run the plain
  action.

## [0.5.0] - 2026-12-04

vile now talks to Vial keyboards over USB: it reads a keyboard's whole
configuration and writes changes back, with a backup journal for every write.
Writes are tested on the firmware harness, the simulator, and one real board
(a Corne v4.1 RP2040); other boards are covered by the harness and simulator
only.

### Added

- Open a layout straight from a connected keyboard, or compare an open file
  with the keyboard (`d7a6dbd`, `33cee4a`, `8788505`).
- Write to keyboard: review the planned changes, approve, and vile writes them
  one by one, reads everything back, and reports whether the keyboard holds
  the layout. Covers keys, combos, tap dances, key overrides, alternate repeat
  keys, QMK settings, encoders, layout options and macros (`c5379db`,
  `92d9d72`).
- Changes that need the keyboard unlocked (macros, and firmware or reset keys
  such as `QK_BOOT`) ask you to hold the unlock keys, then lock the keyboard
  again (`5507397`, `9e722b5`).
- Every write keeps a journal with a backup, so it can be undone even after a
  write cut off mid-way. "Clean up journals…" in the command menu moves old
  journals to the Trash (`e282174`, `59777f0`).
- Command line: `vile device list`, `read`, `compare`, `apply` and `restore`.
  `apply` writes only the sections named with `--sections` (`9cb78d4`,
  `d3e3bcf`, `8ffc236`, `c5a90b9`).
- Macro and tap dance editors show a small keyboard with the keys that use the
  slot (`3cbe074`).
- A pencil beside the layer name renames the layer (`7a8b514`).

### Fixed

- After a write, the layout counts as saved once the keyboard holds it
  (`65888b8`).
- Enter picks the highlighted result in keycode search and the picker
  (`ec596d5`, `10d4e6d`).
- Encoder directions are labelled the right way round (`d4b2667`).

## [0.4.0] - 2026-11-15

0.3.1 and older cannot update themselves. Install 0.4.0 once from this release;
later versions arrive automatically.

### Added

- vile can update itself. Restart to update appears once a new version is
  downloaded. Automatic checks are off by default; turn them on with "Updates:
  turn on automatic checks" in the command menu. "Check for updates" always
  works (`b83bd19`, `5a8e4a7`).

### Fixed

- The macOS app no longer needs Homebrew's `xz`. Earlier macOS builds failed to
  launch on Macs without it (`7893c3b`).
- Box selection picks every key the box touches, not only keys whose centre
  is inside it (`bbce9e7`).

## [0.3.1] - 2026-10-26

### Added

- Rename layers from the layer tab menu or the command palette; a rename is
  one undo step (`84bf507`).

### Fixed

- Board edits (clear, paste, cut, swaps, drags, picker drops, the keycode
  dialog and layer operations) are blocked while a macro draft is unsaved, so
  the draft is never lost (`1436f23`).
- A failed keyboard definition refresh now shows an error instead of failing
  silently (`afd2860`).

### Removed

- The unreachable keyboard shortcuts dialog and its letter-key remapping
  (`deab830`).

## [0.3.0] - 2026-10-26

### Added

- Feature slots work like keys. Clear (Delete), cut, copy, paste and duplicate
  (⌘X, ⌘C, ⌘V, ⌘D) one or several slots; arrows move between slots and
  Shift- or ⌘-click builds a selection. The slot menu adds Rename for combos
  and macros and Enable or Disable for key overrides and alternate repeat,
  with reasons beside unavailable items (`2a9f04b`, `75b6898`, `622cef3`,
  `b98d605`).
- Dragging one slot onto another swaps them and renumbers every key that uses
  either macro or tap dance, in one undo step; Alt-drag copies. The changes
  sheet words these moves and renumberings (`6dffb27`, `2eefa05`, `1ded2e9`).
- Macros and tap dances list the keys that use them as jump links, and
  clearing a slot that keys still use says so (`fa8ba5f`, `967a181`).
- Empty slots offer a new entry, and toasts can jump to what they mention
  (`cd9e19d`, `f8874e3`).

## [0.2.1] - 2026-10-26

### Fixed

- Collapsing or expanding the key inspector no longer moves or resizes the
  board; the inspector floats over the canvas (`8072553`).
- Opening a feature slot's menu no longer greys the workspace, and Escape
  closes it (`29d4b83`).
- Keycode search no longer matches letter by letter across descriptions, so
  exact names such as `KC_TRNS` or `QK_REBOOT` return only their keycode, and
  keys found through layer names rank after real matches (`5158468`,
  `8765eb2`).
- Searching inside an open picker group filters that group, with a way to
  search all keycodes when nothing matches (`284c977`).

### Changed

- The key inspector is narrower (280 px by default, at most 320 px), drops its
  deselect button, and uses segmented controls for the hold choice and the
  modifier side. Hold modifier and Tap modifier are collapsible sections with
  even spacing (`aa76553`–`75be15d`).

## [0.2.0] - 2026-10-25

### Added

- Zoom and pan on the keymap canvas: pinch or Cmd-scroll to zoom around the
  pointer, Cmd-= and Cmd-- to step, Cmd-0 to fit, two-finger scroll or
  middle-drag to pan, and fit / zoom controls in the corner. The fit or zoom
  level is remembered per viewer. Zooming with the controls or the keyboard
  keeps the whole cursor key in view (`e8269a8`, `7daf483`, `318a593`).
- Shift-arrow selection grows and shrinks a box from an anchor, as in a
  spreadsheet. Keyboard view uses the visible grid; Matrix view uses electrical
  rows and columns (`06b8b24`, `4b30ae2`).
- A changes sheet replaces the Review page and the save dialog. The toolbar
  count, Review & save, and Cmd-S open it. It groups changes by layer and
  feature in plain language with jump links, compares with the last save or the
  last commit, and states what saving writes (`88f0396`–`bdaae8e`).
- The sheet summarises intent: swaps, moves, cleared or transparent keys,
  copied layers and slots, and reordered layers each read as one change, and
  the count matches the rows. Uncertain cases fall back to per-key rows
  (`65bb339`–`292626f`).
- Changed fields, feature slots and layer tabs show the yellow changed dot, and
  every marker follows the chosen comparison (`5dee2e9`, `ebe3d0b`).

### Changed

- The key inspector is a collapsible floating card. Fit leaves room for it on
  wide windows; on narrow windows the collapsed card sits below the layer tabs
  (`40651b6`, `499e0a7`, `c0c652d`).
- Marquee selection also starts in the gaps between keys (`263e9aa`).
- The window has a minimum size of 640 × 540 (`f376fde`).
- Releases are built from a tag through one workflow that also publishes the
  assets and checksums (`11fb87f`, `2fadad4`). The README links the latest
  release (`479985c`).

## [0.1.1] - 2026-10-25

### Fixed

- Key override and alternate repeat option rows show the same padded hover
  whether their switch is on or off (`a8864ee`).
- Shift-click and Cmd-click (Ctrl-click on Linux and Windows) add or remove a
  key from the selection (`b9efd4e`).
- Keys removed from the selection no longer look selected. Selected keys use an
  accent ring over their own colour, and the cursor outline shows only during
  keyboard navigation (`24db02c`).
- Marquee selection starts anywhere in the keymap canvas, not only over the
  keyboard (`b344d41`).

### Changed

- Updated direct npm, Rust, and GitHub Actions dependencies to their latest
  compatible stable releases. Enabled TypeScript 7.0.2 through `svelte-check`
  native mode while retaining TypeScript 6.0.3 for the checker API.
- Aligned the pinned Node.js and npm toolchains with 26.12.1 and 12.2.1.

## [0.1.0] - 2026-10-24

This is the first tagged release. It includes the development history from the
first commit through `c7ae730`.

This file uses commit IDs from the rewritten history. The `v0.1.0` tag retains
the original IDs in its changelog as pre-rewrite provenance.

### 2026-10-23

- Added a `.vil` document model with byte-identical round trips, strict Vial v6
  keycode parsing, validation, layer operations with reference renumbering,
  semantic diffs, and atomic file writes (`a0fa00f`–`030bac7`).
- Added CLI validation, inspection, diffs, key edits, and layer operations.
  Commands that change files require `--write` or `--output` to write changes
  (`b10b7d3`, `8b312ee`).
- Added staged editing with undo, diff review, structured keycode edits, and
  editors for combos, macros, tap dances, key overrides, and alternate repeat
  (`fca01d3`, `0e8826a`, `b64e3f6`–`297a153`).
- Added the Tauri desktop app, definition-based geometry, cached Vial keyboard
  definitions, and read-only device requests for identity, geometry, and macro
  capacity (`70daee9`, `3038fac`, `f31ad21`, `1d0fc60`). Device configuration
  writes are not supported.

### 2026-10-24

- Added PNG export for nonblank layers, then included feature entries in the
  export (`1855d29`, `c90f6f0`).
- Reworked the editor around a canvas UI and added clearer keycode picker
  descriptions, theme selection, and keyboard/matrix views (`2670dc5`,
  `64b1488`, `355740f`, `ac419e7`).
- Added copy and drag actions for feature slots, with drag feedback
  (`f374fe4`, `53fb569`).
- Added CI configuration for checks and native bundle builds on macOS, Linux,
  and Windows (`5402502`). The commit history does not establish that these jobs
  passed.

The app edits layouts offline. Save the `.vil` file, then load it onto a keyboard
with Vial. Device requests remain read-only; no live configuration apply or
firmware update is supported.
