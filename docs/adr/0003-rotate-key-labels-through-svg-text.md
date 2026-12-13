# Rotate key labels with their keycaps through SVG text

## Status

Accepted. Supersedes port decision PD10 (rotated outlines with upright labels) in the GPUI port plan.

## Date

2026-12-13

## Context

Some keyboards, such as the Corne's thumb cluster, define rotated keys. The Tauri app rotated each keycap and its legend together. The GPUI port initially painted rotated keycap outlines with upright legends (PD10), because GPUI had no public way to paint rotated text.

A local experiment showed that rotated legends look right. It added a 32-line `Window::paint_glyph_transformed` to a local GPUI clone. The owner does not want vile to depend on a forked or locally patched GPUI.

Upstream GPUI has no text rotation. On 2026-12-11 another user opened discussion zed-industries/gpui#406 about the same limitation. Its follow-up PR zed-industries/gpui#454 (`Window::with_element_transformation`) was a draft with conflicts, no review and an unsigned CLA on 2026-12-13. That PR covers quads, shadows and images, not paths or underlines.

Upstream GPUI already exposes `Window::paint_svg`, which takes a `TransformationMatrix`. Its SVG renderer draws `<text>` with a system font database.

## Options considered

1. **Keep upright legends (PD10).** No risk, but rotated keys do not read like the physical board or like the Tauri app.
2. **Depend on the patched GPUI fork.** Exact glyph rendering, but vile would carry a fork, and every upstream GPUI update would need a rebase. The owner rejected this.
3. **Upstream the glyph patch.** This is the right long-term API, but the timing depends on review. It is also an external action under the owner's account and needs the Zed CLA.
4. **Wait for zed-industries/gpui#454.** That PR has an unknown future, and it does not state that it rotates text.
5. **Paint the legends of rotated keys as SVG `<text>` through `paint_svg` with a rotation matrix.** This uses only upstream APIs.

## Decision

Option 5. On rotated keys, each legend line and the caption are painted as a small SVG `<text>` document through `Window::paint_svg`, rotated about the key centre. Upright keys keep the text-system path. The SVG uses the font family "System Font". GPUI's SVG font database resolves that family to `/System/Library/Fonts/SFNS.ttf`. The names ".SystemUIFont", "system-ui" and "SF Pro" do not resolve. A line that contains emoji stays upright, because `paint_svg` paints a single-colour mask.

## Consequences

- No fork. The `glyph-rotation` branches in vile and in the local GPUI clone are only reference material.
- At 1:1, the rotated legends use the same SF face as the upright ones (usvg sets the optical-size axis from the font size). At 400% zoom they show no blur. GPUI caches each raster by path and size, so every zoom level is rasterized fresh. The cost is one atlas tile per legend line per zoom level.
- The 2x screenshot harness showed no measurable frame-time regression. That measurement is dominated by screenshot readback, so it bounds the cost only loosely.
- Not verified: rendering on a real 1x display, where `paint_svg` downsamples a 2x raster, and on Linux, where the font-family mapping is untested.
- If upstream GPUI gains rotated text, replace this path with it and drop the SVG documents.
