# Design language

Every surface follows these named principles. Reviews cite them by name. Reference look: GNOME HIG, KDE HIG, Windows 11 Fluent.

## Principles

- **Progressive disclosure** (HIG): at a glance only the main choice and the primary action. Secondary settings, metadata and modes sit behind an Options popover or a disclosure. The screenshot tool is the model.
- **Design tokens**: colors, radii, spacing and type come only from `Theme` config defaults (orange accent). No hardcoded values, and no journey fixture colors (blue wallpaper, pink `#fd13b7` outline).
- **Grid alignment / Gestalt continuity**: edges share lines. Popover and menu edges align with their trigger and the content grid. Row text aligns with column text. No columns floating apart.
- **Sidebar rhythm**: keep disclosure headers visually quieter than destinations. Align header and item labels to the same leading grid, center icons and chevrons in their shared column, and use one gap between groups in both expanded and collapsed states. Hover changes paint without moving or enlarging a row.
- **8-point spacing system**: padding and gaps on a 4/8 px grid, symmetric per side. Inside compound controls:
  - equal L/R padding
  - one icon–label gap
  - equal gaps on both sides of dividers
  - square chevron segments
  - label-to-shortcut gap ≥24 px
- **Visual hierarchy / restraint**:
  - accent used sparingly; no oversized accent blocks or heavy boxes and outlines
  - primary buttons match their peers' height and weight
  - no stacked outlined buttons as settings
- **List-row settings pattern** (GNOME/Fluent): settings are menu rows with the label left and the value or control right. Never "Label · Value" button text. Never single-option choices.
- **Typography**: regular-weight Inter, no fallback fonts, no heavy bold. Glyph baselines snap to whole pixels.
- **Iconography**: shared vector icon set only. No Unicode or tofu glyphs as icons.
- **Affordance and signifiers** (Norman): controls behave as they look.
  - A down chevron opens a dropdown anchored below the field.
  - Right chevrons alone open side flyouts.
  - Up chevrons open upward.
  - Focus rings appear only for keyboard focus.
  - Every visible control works.
- **Pixel snapping**: outlines, rounded rects and insets snap to physical pixels at every scale, 1.15 included. Strokes stay uniform on all sides, and nothing clips.
- **Content-fit sizing**: surfaces size to their content in whole units, such as whole rows of tiles. No big empty boxes, and no partly cut items in the initial view.

## Review evidence

- Crops are unresampled physical pixels, cropped and never resized. Overviews and 2× details come from captures at output scale 1 and 2. Fractional checks are native 1.15 crops labeled as such. Backdrops come from the real current UI (`just shot`).
- Run `just shot --list` for surfaces and states. Use `just shot <surface> [--state X] [--renderer software|vulkan]` for both crops, or add `--scale 1.15` for a labeled fractional crop.
- The audit reports measured padding and gaps per side and names each principle checked.
- Show the whole flow in one ordered storyboard, clip or interactive mockup. Start where the user acts, show the choices and changes as they interact, and end on the visible result. Include alternate paths affected by the change. Show motion through key frames or playback, and use full-output views when the desktop is part of the interaction.
- For sidebar changes, compare adjacent expanded and collapsed groups against the current sidebar at the same scale. Measure label starts, row heights, group gaps and both insets of trailing controls before owner review.
