//! One complete toast frame: every card, its fade and the remaining-time bars.

use crate::{bars::Bars, motion::ActionTint, reply::Reply, sprites::Sprites, toast::Stack};
use stilra_notifications::Notifications;
use stilra_ui::{
    Rect, Scale, Shapes, Text, Theme,
    interact::{Focus, Interact},
    widgets::{Brush, Widgets},
};

/// What a frame shows besides the stack itself.
pub struct Inputs<'a> {
    pub history: &'a Notifications,
    pub pointer: &'a Interact,
    pub tint: &'a ActionTint,
    pub focus: &'a Focus,
    pub reply: &'a Reply,
    /// Bar fills of opaque cards, painted last.
    pub fills: &'a [Rect],
    /// Bar fills of fading cards, painted under their fade.
    pub fading_fills: &'a [Rect],
}

/// Clear `pixels` and paint the stack over them: fading cards and their bars under the
/// fade, then opaque cards, then the bars, which `bars` captures the backdrops of. With
/// `sprites`, cards that only move or fade are copied from their earlier paint; returns
/// whether they were.
pub fn paint(
    (text, theme, shapes): (&mut Text, &Theme, &mut Shapes),
    pixels: &mut [u32],
    (area, scale, stride): (Rect, Scale, usize),
    (stack, bars, sprites): (&Stack, &mut Bars, Option<&mut Sprites>),
    inputs: &Inputs<'_>,
) -> bool {
    let copied = sprites.is_some_and(|sprites| {
        let paint = crate::sprites::CardPaint {
            text,
            theme,
            shapes,
            stack,
            scale,
            inputs,
        };

        sprites.paint(paint, pixels, area, stride)
    });

    if !copied {
        let mut repair = crate::overlaps::Overlaps::default();
        repair.begin(shapes.frosting());
        let paint = |brush: &mut Brush, fading| {
            stack.paint(
                brush,
                inputs.history,
                (inputs.pointer, inputs.tint),
                (inputs.focus, inputs.reply),
                |card| card.alpha > 0 && (card.alpha < 255) == fading,
            );
        };

        pixels.fill(0);
        Widgets::new(text, theme, shapes).draw(pixels, area, scale, |brush| {
            paint(brush, true);
            Stack::paint_timers(brush, inputs.fading_fills);
        });
        stack.fade(pixels, stride, scale);
        repair.fading((text, theme, scale, stack, inputs), pixels, stride);
        Widgets::new(text, theme, shapes).draw(pixels, area, scale, |brush| paint(brush, false));
    }

    bars.capture(stack, pixels, stride, scale);
    Widgets::new(text, theme, shapes).draw(pixels, area, scale, |brush| {
        Stack::paint_timers(brush, inputs.fills)
    });

    copied
}
