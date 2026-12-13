# Isolate the Tauri comparison build on macOS

## Status

Accepted

## Date

2026-12-12

## Context

The GPUI migration retained the macOS bundle identifier `com.eduardocorrea.vile`.
The last Tauri frontend and host are available at the `tauri-final` tag.
Comparing both native applications requires them to coexist on the same Mac.
Both versions use the bundle identifier to locate cached keyboard definitions
and write journals. The local installer at that tag already builds GPUI and
replaces `/Applications/vile.app`.

## Options considered

- Run the archived Svelte frontend with a simulated host. This covers visual
  comparisons but omits the Tauri webview, native menus and file dialogs.
- Rename the original app bundle in Finder. The filenames would differ, but
  both applications would still use the same identifier and data directory.
- Build the tagged Tauri host and frontend with a separate macOS identity.
  This keeps the native behavior and requires a separate definition cache.

## Decision

Build the comparison copy from an isolated archive of `tauri-final` using the
tagged Tauri CLI. Override the product name and window title to `vile-tauri`
and the identifier to `com.eduardocorrea.vile-tauri`. Create only the local
app bundle, sign it ad hoc and place it in `~/Applications`. Keep the shipping
GPUI identity and installation path unchanged.

## Consequences

The two apps can run side by side with independent application data. The
comparison build starts without the GPUI keyboard cache. For the Corne v4
comparison, seed its cache from the repository's `corne-owner` profile so
the same layout renders the physical keyboard instead of the matrix fallback.

This setup does not exercise migration of an existing user profile. Both
apps can still save to the same layout path, so use separate copies when
comparing edits. The comparison build retains the original updater code.
Installing an update into that copy would invalidate it as a reference.
