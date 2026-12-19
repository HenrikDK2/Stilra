# Desktop UI

Applies to `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot`, and desktop apps. Follow [design](../../development/design.md) and [WM pixels](../../development/wm-pixels.md).

- **Pixel verification.** Run `wm-pixels` or capture rendered frames for visual changes; inspect output across 1x and fractional HiDPI scales (1.25x, 1.5x, 2x) and narrow/wide sizes.
- **No clipping or overlap.** Long titles, localized labels, notifications, and narrow panels ellipsize or wrap cleanly without clipping glyphs or overlapping controls.
- **HiDPI & seams.** Align borders, icons, and surfaces to physical pixels; no 1 px gaps, blurry subpixel strokes, or stale damage artifacts during resize or scroll.
- **Theme & token consistency.** Use shared theme tokens and `libs/` widgets from first use; never hardcode one-off colors, radii, or spacing.
- **Input & focus.** Keyboard navigation, focus rings, Escape/cancel, and pointer hover/press states work consistently, including across popups and layer-shell surfaces.
- **Empty & error states.** Missing icons, empty lists, slow IO, or denied permissions render cleanly without layout jumps or blank frames.

**Siblings:** list every other surface, panel item, or dialog sharing the touched widget or theme token.
