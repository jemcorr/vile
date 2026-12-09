# Manual IME / dead-key checklist (about 5 minutes)

Launch from the repo root: `cargo run -p vile-desktop -- "$PWD/tests/fixtures/corne.vil"`
Press ⌘F to open the search input and click into it. Clear it (⌘A, Backspace) between steps.

Setup: System Settings > Keyboard > Input Sources: add "U.S. International - PC".

| # | Input source | Keys | Expected |
|---|---|---|---|
| 1 | US International | `´` then `a` | `´` shows underlined, then becomes `á` |
| 2 | US International | `~` then `n` | `ñ` |
| 3 | US International | `"` then `u` | `ü` |
| 4 | US International | `´` then Space | `´` (plain, no underline left) |
| 5 | US International | `´` then `x` | `´x`, nothing stuck underlined |
| 6 | Any | ⌃⌘Space, pick an emoji | emoji inserted at the cursor |
| 7 | Any | Backspace after a skin-tone emoji (👍🏽) | whole emoji removed in one press |
| 8 | Any | copy text elsewhere, ⌘V in field | text pasted (newlines become spaces) |
| 9 | Any | type `abc`, ⌘Z | see note |

Also check: the dead-key accent sits at the caret (bounds_for_range), and ⌘A / ⌘C / ⌘X work.

Note on 9: `TextInput` has no undo action bound. Record what ⌘Z does (nothing, or it reaches the app-level undo). That is the expected current behaviour, not a pass/fail on the input.
