# Route vim keys through a root key interceptor

## Status

Accepted. Supersedes the key-normalization part of ADR 0004 (vim mode as a headless key translation layer).

## Date

2026-12-14

## Context

ADR 0004 placed the vim state machine in `vile-app-core` and planned a shared key-normalization helper that every view would call instead of matching raw arrow-key strings. A survey of the code found the raw matches in more places than the plan listed: about ten views in `vile-desktop` and five components in `vile-ui` (`focus.rs`, `list.rs`, `overlay.rs`, `controls.rs`, `palette.rs`). Several of those handlers sit beside a text input (palette, picker search, keycode dialog), where `j` and `k` must type letters.

Upstream GPUI (revision `322df1c`, the one in `Cargo.lock`) offers three public pieces that make a central hook possible:

- `capture_key_down` runs listeners root-first, before any focused view sees the event.
- `Window::dispatch_keystroke` dispatches a synthesized keystroke through the normal path.
- `Window::context_stack` returns the focused key contexts; vile's text input registers the `TextInput` context.

## Options considered

1. **Shared helper in every handler (ADR 0004).** Touches about fifteen files, and each new view must remember to call it. Each handler near a text input needs its own exclusion.
2. **One capture-phase interceptor at the shell root.** When vim mode is on and the context stack has no `TextInput`, the interceptor feeds the key to the vim state machine. A motion stops the event and dispatches the equivalent arrow, Home, End, PageUp or PageDown keystroke (with Shift in visual mode), deferred to avoid a nested dispatch. A verb runs the existing command. Unknown keys pass through.

## Decision

Option 2. Views keep their arrow handling unchanged and receive synthesized keystrokes. The headless state machine of ADR 0004 stays.

## Consequences

- No refactor of existing views; vim mode off leaves every key path untouched.
- Any future view that handles arrows works with vim motions automatically.
- Lists that sit behind a search field (palette, picker search) do not get `j`/`k`, because focus is in a text input there. Arrows still work in them.
- Behavior depends on the `TextInput` key context staying on every text field; a text field without it would receive vim motions.
- Synthesized keystrokes are a second dispatch per motion; the cost is one extra event per key press.
