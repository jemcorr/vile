# Add vim mode as a headless key translation layer

## Status

Accepted. Key-normalization helper superseded by ADR 0005.

## Date

2026-12-14

## Context

vile is keyboard-driven: a registry of shortcuts in `vile-app-core::registry` feeds GPUI key bindings, the native menu, the command palette and the shortcuts sheet. Bare letter keys deliberately do nothing today. A full vim mode should drive every focusable region with vim motions and run edits with vim verbs, behind a toggle that is off by default.

Two facts shape the design:

- Navigation is not central in the desktop crate. About ten views match raw keystroke strings (`"left"`, `"up"`, …) in their own `on_key_down` handlers. The roving logic itself is central (`focus.rs`: `NavKey`, `Roving1D`, `Roving2D`).
- The keyboard runs the Gallium layout in firmware. The OS, and therefore the app, sees only the letter the firmware sends, never a physical key position.

## Options considered

1. **GPUI-native keymap contexts with multi-stroke bindings** (the approach Zed's vim mode uses). Rejected: vile's navigation lives in raw `on_key_down` handlers, not GPUI actions, and GPUI keymaps sit outside the headless `AppModel` tests. The shortcut table would no longer have one source.
2. **A headless vim state machine in `vile-app-core`, plus one shared key-normalization helper in `vile-desktop`.** Vim keys resolve to the same `NavKey` values and `CommandId` commands that arrows and ⌘ shortcuts already use.

Sub-decisions:

- **Letters or positions.** Binding by physical position is impossible, because the layout lives in firmware. Bindings match letters, as plain vim does; on Gallium, `h j k l` sit at their Gallium positions.
- **Linux `Ctrl+R`.** It is Rename layer today and is vim's redo. With vim mode on, `Ctrl+R` is redo; Rename layer remains in the palette and the `⌥Enter` menu. macOS uses `⌘R` for rename, so there is no collision there.
- **Selection.** `v` toggles visual mode and motions extend the selection. Shift+arrows keep working. `H J K L` stay unbound.
- **Multi-key prefixes (`gg`, `dd`, `⌃w w`).** No timeout. Esc or any key that does not continue the prefix clears it.
- **Toggle.** A setting plus a palette command and a checked View menu item; no default shortcut.

## Decision

Implement option 2. `Settings::vim_mode` (default false) gates a `Vim` state machine in `vile-app-core/src/vim.rs` that returns a navigation step, an existing `CommandId`, a pending prefix, or pass-through. Vim bindings live in one static table beside `SHORTCUTS`. Text fields never see vim. Actions that touch the keyboard hardware (write, approve, unlock, clean journals, restart to update) never get a bare vim key.

Work lands in phases, first a refactor with no behavior change that routes every view's arrow handling through one helper.

## Consequences

- With vim mode off, behavior is unchanged; a regression test keeps bare letters inert.
- Every edit runs through existing commands, so undo, staging, diff and journal invariants hold without new code paths.
- The vim layer is fully testable without GPUI.
- On Gallium, vim letters are not on a home row.
- Linux users with vim mode on lose `Ctrl+R` for Rename layer.
- Out of scope for the first version: vim editing inside text fields, counts, dot repeat, marks and registers.
