# Reserve space for feature inspection in the GPUI editor

## Status

Accepted

## Date

2026-12-12

## Context

Vile's Tauri frontend separated each feature editor into a list, a scrollable
form, and an article inside the form. The article capped content at 720 logical
pixels. The GPUI port put the border, background, padding and scrolling on
one flex item. At a window width of 1792, the painted editor grew from 754
to 1408 pixels across Combos, Macros, Tap dances, Key overrides and Alt repeat.

The port also shared the keyboard canvas's floating inspector with those
editors. Selecting Trigger covered four switch centers in Key overrides at
both 1100 × 760 and 1792 × 1084. At 640 × 540 a click on Replace opened the
picker for Trigger. Checking bounds before field selection missed both failures.

## Options considered

- Cap each editor's controls independently. The painted card would still
  stretch, and the inspector could still intercept input.
- Restore just the card's width. This preserves the intended measure on large
  windows but has no effect when the form is already narrower than the cap.
- Copy the web layout's small-window rule and stack the inspector above the
  editor through 1100 pixels. In the WebKit comparison, the selected-field
  form initially had 57 pixels of height at 1100 × 760 and zero at 640 × 540.
- Keep the inspector in a separate column during feature inspection and
  adapt the slot list and form to their remaining width. This leaves more
  vertical room for field editing at the cost of earlier wrapping.

## Decision

Use one shared, left-aligned card inside the scrolling form. Give the card a
maximum outer width of 754 pixels, including two 16-pixel insets and two
one-pixel borders. Let it grow vertically with its content.

Keep floating inspection on Keymap. When editing a feature field, place the
same inspector in the workspace layout and reserve space for the picker bar.
Use the width left after inspection to choose between side-by-side and
stacked list and form layouts. The list and the form scroll independently.

## Consequences

The card stops growing on wide displays. The space to its right stays clear
unless the inspector needs it. Resizing or collapsing the inspector can
change the editor layout. On narrow windows this deliberately differs from
the original web breakpoint with a field selected. More vertical scrolling
can be necessary for longer lists and forms.

Tests must distinguish the painted card from its scroll viewport, exercise
actual clicks after selecting a field, and include widths where the cap takes
effect. Screenshots at the old 1100-pixel default could never expose a
missing 754-pixel cap with a 320-pixel list and the original gutters.
