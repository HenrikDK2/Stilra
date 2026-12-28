//! Canonical origin rendering and clipped alpha blitting of one card sprite.

use super::{ActionKind, CardPaint, Key};
use crate::{motion::fade_into, toast::Stack};
use stilra_ui::{
    Rect, Scale, Shapes,
    widgets::{NoticeAction, Widgets, paint_action},
};

pub(super) struct Sprite {
    pub(super) key: Key<'static>,
    pub(super) width: usize,
    pub(super) pixels: Vec<u32>,
    /// Glass shapes the card registers, relative to its origin.
    pub(super) frost: Vec<(Rect, i32)>,
    pub(super) used: bool,
}

/// Physical rectangle occupied by a canonical sprite placed at logical `area`.
pub(crate) fn sprite_rect(area: Rect, scale: Scale) -> Rect {
    Rect::new(
        scale.physical(area.x),
        scale.physical(area.y),
        scale.physical(area.width),
        scale.physical(area.height),
    )
}

/// Paint `key.card` and `key.actions` at the logical origin into a buffer the size of the card.
pub(super) fn render(paint: &mut CardPaint<'_>, shapes: &mut Shapes, key: Key<'static>) -> Sprite {
    let frosting = paint.shapes.frosting();
    let CardPaint {
        text,
        theme,
        scale,
        inputs,
        ..
    } = paint;
    let scale = *scale;
    let physical = key.card.area.scaled(scale);
    let width = physical.width.max(0) as usize;
    let mut pixels = vec![0; width * physical.height.max(0) as usize];
    shapes.begin_frost(frosting);

    Widgets::new(text, theme, shapes).draw(&mut pixels, key.card.area, scale, |brush| {
        Stack::paint_card(brush, &key.card, inputs.history, inputs.reply);

        for action in &key.actions {
            match action.kind {
                ActionKind::More if action.state.focus => {
                    brush.focus_ring(action.area.inset(4), 8);
                }
                ActionKind::More => {}
                ActionKind::Dismiss => paint_action(
                    brush,
                    action.area,
                    &action.label,
                    NoticeAction::Dismiss(1),
                    (action.state, f32::from_bits(action.tint)),
                ),
                ActionKind::Choice => paint_action(
                    brush,
                    action.area,
                    &action.label,
                    NoticeAction::Choice,
                    (action.state, f32::from_bits(action.tint)),
                ),
            }
        }
    });

    let frost = shapes.frost_shapes().to_vec();

    Sprite {
        key,
        width,
        pixels,
        frost,
        used: false,
    }
}

/// Copy the sprite, faded by `alpha`, to its physical place `at`, clipped to the
/// `(stride, rows)` surface.
pub(super) fn blit(
    pixels: &mut [u32],
    (stride, rows): (usize, usize),
    at: Rect,
    (sprite, alpha): (&Sprite, u8),
) {
    let (left, top) = (at.x.max(0), at.y.max(0));
    let right = (at.x + sprite.width as i32).min(stride as i32);
    let height = (sprite.pixels.len() / sprite.width.max(1)) as i32;
    let bottom = (at.y + height).min(rows as i32);

    if right <= left || bottom <= top {
        return;
    }

    let span = (right - left) as usize;

    for row in top..bottom {
        let source = (row - at.y) as usize * sprite.width + (left - at.x) as usize;
        let target = row as usize * stride + left as usize;
        fade_into(
            &mut pixels[target..target + span],
            &sprite.pixels[source..source + span],
            alpha,
        );
    }
}
