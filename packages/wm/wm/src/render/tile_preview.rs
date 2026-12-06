use crate::{animation::Highlight, scale::Scale};
use wm_core::layout::Rect;

pub(super) fn paint_tile_preview(
    highlights: Option<impl Iterator<Item = Highlight>>,
    scale: Scale,
    target: (&mut [u8], usize),
    damage: Rect,
    painted: &mut Option<Rect>,
    background: [u8; 4],
) {
    for highlight in highlights.into_iter().flatten() {
        let area = highlight.rect.clip(damage);

        if area.is_empty() {
            continue;
        }

        let (frame, stride) = (&mut *target.0, target.1);
        let under = super::animated::beneath(frame, stride, damage, *painted, background);
        let result: Result<(), std::convert::Infallible> =
            spans(highlight, scale, area, |rect, color| {
                super::fill::blend_rect(frame, stride, rect, color);
                Ok(())
            });
        result.unwrap();
        *painted = Some(under.union(area));
    }
}

/// Draw the rounded interior and outline as disjoint spans shared by both renderers.
pub(crate) fn spans<E>(
    highlight: Highlight,
    scale: Scale,
    clip: Rect,
    mut draw: impl FnMut(Rect, [u8; 4]) -> Result<(), E>,
) -> Result<(), E> {
    let rect = highlight.rect;

    if rect.clip(clip).w == 0 || rect.clip(clip).h == 0 {
        return Ok(());
    }

    let radius = scale.to_physical(6).min(rect.w.min(rect.h) / 2);
    let width = scale.to_physical(2).max(1);
    let mut fill = highlight.color;
    fill[3] /= 5;
    let mut draw = |rect: Rect, color| {
        let visible = rect.clip(clip);

        if visible.w > 0 && visible.h > 0 {
            draw(visible, color)?;
        }

        Ok(())
    };

    let mut row = |y, height, outer, inner| {
        let span = |left, right| Rect::new(rect.x + left, y, rect.w - left - right, height);

        if 2 * inner >= rect.w {
            draw(span(outer, outer), highlight.color)
        } else {
            let edge = inner - outer;
            draw(Rect::new(rect.x + outer, y, edge, height), highlight.color)?;
            draw(span(inner, inner), fill)?;
            draw(
                Rect::new(rect.x + rect.w - inner, y, edge, height),
                highlight.color,
            )
        }
    };

    let band = radius.max(width).min(rect.h / 2);

    for offset in 0..band {
        let outer = inset(radius, offset);

        let inner = if offset < width {
            rect.w
        } else {
            width + inset((radius - width).max(0), offset - width)
        };
        row(rect.y + offset, 1, outer, inner)?;
        row(rect.y + rect.h - 1 - offset, 1, outer, inner)?;
    }

    let middle_height = rect.h - 2 * band;
    let middle_inset = if band < width { rect.w } else { width };
    row(rect.y + band, middle_height, 0, middle_inset)
}

fn inset(radius: i32, offset: i32) -> i32 {
    let dy = (f64::from(radius - offset) - 0.5).max(0.);
    let radius = f64::from(radius);

    (radius - (radius * radius - dy * dy).max(0.).sqrt()).round() as i32
}
