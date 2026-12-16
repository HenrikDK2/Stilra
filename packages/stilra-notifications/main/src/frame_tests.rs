//! Copied cards must be the pixels and glass shapes a full repaint gives.

use crate::{
    bars::Bars,
    frame::{self, Inputs},
    slide_fixture::Slide,
    sprites::Sprites,
};
use stilra_ui::{Rect, Scale, Shapes};

fn frames(mut slide: Slide, units: u32) -> usize {
    let scale = Scale::from_units(units);
    let area = Rect::new(0, 0, slide.stack.width, slide.height);
    let stride = scale.physical(area.width) as usize;
    let len = stride * scale.physical(area.height) as usize;
    // Stale pixels from before the animation must not show through.
    let (mut repaint, mut copy) = (vec![0; len], vec![0x5a5a_a5a5; len]);
    let (mut plain, mut cached) = (Shapes::default(), Shapes::default());
    let mut sprites = Sprites::default();
    let (mut bars, mut copied_bars) = (Bars::default(), Bars::default());
    let theme = slide.config.theme.clone();
    let mut copied = 0;

    for index in 0..30 {
        let stack = slide.placed(index);
        let now = std::time::Instant::now();
        let (fills, fading_fills) = (
            stack.timer_fills(&slide.history, now),
            stack.fading_fills(&slide.history, now),
        );
        let inputs = Inputs {
            history: &slide.history,
            pointer: &slide.pointer,
            tint: &slide.tint,
            focus: &slide.focus,
            reply: &slide.reply,
            fills: &fills,
            fading_fills: &fading_fills,
        };
        let geometry = (area, scale, stride);

        plain.begin_frost(true);
        frame::paint(
            (&mut slide.text, &theme, &mut plain),
            &mut repaint,
            geometry,
            (&stack, &mut bars, None),
            &inputs,
        );
        cached.begin_frost(true);
        let reused = frame::paint(
            (&mut slide.text, &theme, &mut cached),
            &mut copy,
            geometry,
            (&stack, &mut copied_bars, Some(&mut sprites)),
            &inputs,
        );
        let mut glass = (
            plain.frost_shapes().to_vec(),
            cached.frost_shapes().to_vec(),
        );
        glass.0.sort_by_key(|(rect, _)| (rect.y, rect.x));
        glass.1.sort_by_key(|(rect, _)| (rect.y, rect.x));

        assert!(repaint == copy, "frame {index} at {units}/120 differs");
        assert_eq!(glass.0, glass.1, "glass of frame {index} at {units}/120");
        copied += usize::from(reused);
    }

    copied
}

#[test]
fn copied_cards_match_a_repaint_at_every_scale() {
    for units in [120, 150, 180, 240] {
        let (arrival, dismissal) = (
            frames(Slide::arrival(), units),
            frames(Slide::dismissal(), units),
        );
        frames(Slide::crossing(), units);

        if units % 120 == 0 {
            assert!(
                arrival > 20 && dismissal > 20,
                "{arrival} {dismissal} at {units}"
            );
        }
    }
}
