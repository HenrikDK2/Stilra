use std::ops::Range;

use crate::{Painter, Rect, Rgba, Scale, Text, Theme, text::Style};

use super::{Brush, ItemSelection};

/// Height of one caption line in logical pixels.
pub const LINE: i32 = 17;
/// Caption lines shown by an unselected tile.
pub const COLLAPSED_LINES: usize = 2;
/// Horizontal inset of caption text inside the tile label area.
pub const INSET: i32 = 5;
/// A full caption never has more lines than this, so a hostile name stays bounded.
const MAX_LINES: usize = 64;

pub const STYLE: Style = Style::new(13, 500);

fn breaks_after(character: char) -> bool {
    matches!(character, '-' | '_' | '.' | ' ')
}

fn joins_previous(character: char) -> bool {
    matches!(character as u32,
        0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff
        | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f | 0x200d | 0x200c)
}

/// Byte ranges covering all of `name`, each fitting `width` logical pixels. Lines break after
/// `-`, `_`, `.` and spaces when one is close enough to the limit, otherwise at the last
/// character that fits. Trailing spaces stay with their line.
pub fn wrap_lines(text: &mut Text, name: &str, width: i32, scale: Scale) -> Vec<Range<usize>> {
    let area = Rect::new(0, 0, width.max(1), LINE);
    let mut lines = Vec::new();
    let mut start = 0;

    while start < name.len() {
        let rest = &name[start..];
        let fit = text.line_end(rest, STYLE, area, scale);

        if fit >= rest.len() || lines.len() + 1 == MAX_LINES {
            lines.push(start..name.len());
            return lines;
        }

        let mut cut = fit;

        if !rest[cut..].starts_with(' ')
            && let Some(preferred) = rest[..fit]
                .char_indices()
                .filter(|&(_, character)| breaks_after(character))
                .map(|(at, character)| at + character.len_utf8())
                .next_back()
            && preferred * 2 >= fit
        {
            cut = preferred;
        }

        while cut > 0 && rest[cut..].chars().next().is_some_and(joins_previous) {
            cut = rest.floor_char_boundary(cut - 1);
        }

        if cut == 0 {
            cut = fit;
        }

        lines.push(start..start + cut);
        start += cut;
    }

    if lines.is_empty() {
        lines.push(0..0);
    }

    lines
}

/// Logical pixels a full caption extends below the two-line label area.
pub fn overhang(lines: usize) -> i32 {
    lines.saturating_sub(COLLAPSED_LINES) as i32 * LINE
}

/// Vertical padding of the caption pill above and below its lines.
pub const PAD: i32 = 1;

/// The selected caption's container: an opaque card (the caption covers tiles below it)
/// lightly tinted with the accent, like the sidebar selection, with a hairline edge.
pub(crate) fn paint_pill(painter: &mut Painter, theme: &Theme, pill: Rect, strength: f32) {
    let base = Rgba {
        alpha: 255,
        ..theme.popover
    };

    painter.fill(pill, 8, fade(base, strength));
    painter.fill(pill, 8, fade(theme.soft, strength));
    painter.ring(pill, 8, 1, fade(theme.border, strength));
}

pub(crate) fn fade(color: Rgba, factor: f32) -> Rgba {
    Rgba {
        alpha: (f32::from(color.alpha) * factor.clamp(0.0, 1.0)).round() as u8,
        ..color
    }
}

/// Paint one centered caption line, returning its logical width.
pub fn paint_line(brush: &mut Brush, value: &str, row: Rect, color: Rgba, draw: bool) -> i32 {
    let scale = brush.painter.scale();
    let value = value.trim_end();
    let Some(label) = brush.text.ellipsized(value, STYLE, row, scale) else {
        return 0;
    };

    let width = scale.logical_ceil(label.width()).min(row.width);

    if draw {
        let text = row.place(width, row.height, 0.5, 0.5);
        label.draw(&mut brush.painter.canvas, text, color, scale);
    }

    width
}

/// Logical width of the widest of `lines` of `name`.
pub fn widest(brush: &mut Brush, name: &str, lines: &[Range<usize>], inner: i32) -> i32 {
    let scale = brush.painter.scale();
    let mut widest = 0;

    for line in lines {
        let value = name[line.clone()].trim_end();
        let width = brush
            .text
            .label(value, STYLE, LINE, scale)
            .map_or(0, |label| scale.logical_ceil(label.advance()));
        widest = widest.max(width);
    }

    widest.min(inner)
}

impl ItemSelection {
    /// Paint the focused tile's caption over the tiles below it: one pill behind every line
    /// of the full name, easing between the two-line label (`progress` 0) and the full name
    /// (`progress` 1). Both texts cross-fade.
    pub(super) fn expanded_caption(
        self,
        brush: &mut Brush,
        name: &str,
        label: Rect,
        progress: f32,
    ) {
        let width = (label.width - 2 * INSET).max(0);
        let first = Rect::new(label.x + INSET, label.y, width, LINE);
        let scale = brush.painter.scale();
        let lines = wrap_lines(brush.text, name, width, scale);
        let shown = lines.len().max(1) as i32;
        let collapsed = shown.min(COLLAPSED_LINES as i32) * LINE;
        let height = collapsed + (((shown * LINE - collapsed) as f32) * progress).round() as i32;
        let strength = self.opacity().max(progress);
        let ink = brush.theme.text1;
        let end = brush.text.line_end(name, STYLE, first, scale);
        let head = name[..end].to_owned();
        let tail = name[end..].trim_start().to_owned();
        let mut wide = widest(brush, name, &lines, width);

        if progress < 1.0 {
            let short = paint_line(brush, &head, first, ink, false)
                .max(paint_line(brush, &tail, first, ink, false));
            wide = short + (((wide - short) as f32) * progress).round() as i32;
        }

        let pill = Rect::new(
            label.x + (label.width - wide - 2 * INSET) / 2,
            label.y - PAD,
            wide + 2 * INSET,
            height + 2 * PAD,
        );
        paint_pill(brush.painter, brush.theme, pill, strength);

        if progress < 1.0 {
            let faded = fade(ink, 1.0 - progress);
            paint_line(brush, &head, first, faded, true);

            if !tail.is_empty() {
                paint_line(brush, &tail, first.offset(0, LINE), faded, true);
            }
        }

        for (index, line) in lines.iter().enumerate() {
            let row = first.offset(0, index as i32 * LINE);
            paint_line(brush, &name[line.clone()], row, fade(ink, progress), true);
        }
    }
}
