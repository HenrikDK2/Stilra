use super::outline::extents;
use crate::animation::Zone;
use wm_core::layout::Rect;

#[cfg(test)]
mod shots;

/// Straight RGBA fill and 1 px rim of the drop zone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Colors {
    pub fill: [u8; 4],
    pub edge: [u8; 4],
}

impl Colors {
    /// The `tile-preview` token as the fill, the `border` token as the rim.
    pub(crate) fn of(theme: &stilra_config::Theme) -> Self {
        let straight = |c: stilra_color::Rgba| [c.red, c.green, c.blue, c.alpha];

        Self {
            fill: straight(theme.tile_preview),
            edge: straight(theme.border),
        }
    }
}

impl crate::state::State {
    pub(crate) fn tile_preview_colors(&self) -> Colors {
        Colors::of(&self.theme)
    }
}

/// Hands `paint` the non-overlapping pieces of the rounded zone inside `clip`
/// with their straight RGBA color, the zone opacity applied.
pub(crate) fn paint_zone<E>(
    zone: Zone,
    colors: Colors,
    clip: Rect,
    mut paint: impl FnMut(Rect, [u8; 4]) -> Result<(), E>,
) -> Result<(), E> {
    let Zone {
        rect,
        alpha,
        radius,
    } = zone;
    let tint = |color: [u8; 4]| {
        let [r, g, b, a] = color;
        [r, g, b, (u32::from(a) * u32::from(alpha) / 100) as u8]
    };

    let (fill, edge) = (tint(colors.fill), tint(colors.edge));
    let mut piece = |x0: i32, x1: i32, y: i32, h: i32, color: [u8; 4]| {
        let piece = Rect::new(x0, y, x1 - x0, h).clip(clip);

        if piece.is_empty() {
            Ok(())
        } else {
            paint(piece, color)
        }
    };

    if rect.w < 4 || rect.h < 4 {
        return piece(rect.x, rect.x + rect.w, rect.y, rect.h, fill);
    }

    let radius = radius.clamp(1, rect.w.min(rect.h) / 2);
    let inner = rect.inset_by(1);
    let (left, right, bottom) = (rect.x, rect.x + rect.w, rect.y + rect.h);

    let cuts = |y: i32| {
        let [start, end] = extents(rect, [radius; 4], y);

        if y == rect.y || y == bottom - 1 {
            return [(start, end, edge), (end, end, edge), (end, end, edge)];
        }

        let [a, b] = extents(inner, [(radius - 1).max(0); 4], y);
        let (a, b) = (a.clamp(start, end), b.clamp(start, end));

        [(start, a, edge), (a, b, fill), (b, end, edge)]
    };

    for y in (rect.y..rect.y + radius).chain(bottom - radius..bottom) {
        for (x0, x1, color) in cuts(y) {
            piece(x0, x1, y, 1, color)?;
        }
    }

    let (top, low) = (rect.y + radius, bottom - radius);

    if low > top {
        piece(left, left + 1, top, low - top, edge)?;
        piece(left + 1, right - 1, top, low - top, fill)?;
        piece(right - 1, right, top, low - top, edge)?;
    }

    Ok(())
}

pub(super) fn paint_tile_preview(
    preview: Option<(Zone, Colors)>,
    target: (&mut [u8], usize),
    damage: Rect,
    painted: &mut Option<Rect>,
    background: [u8; 4],
) {
    let Some((zone, colors)) = preview else {
        return;
    };

    let area = zone.rect.clip(damage);

    if area.is_empty() {
        return;
    }

    let (frame, stride) = target;
    let under = super::animated::beneath(frame, stride, damage, *painted, background);
    let Ok::<_, std::convert::Infallible>(()) = paint_zone(zone, colors, damage, |rect, color| {
        super::fill::blend_rect(frame, stride, rect, color);
        Ok(())
    });
    *painted = Some(under.union(area));
}
