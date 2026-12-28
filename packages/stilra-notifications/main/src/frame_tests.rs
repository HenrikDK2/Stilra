//! Copied cards must match a repaint at integer scales and whole-pixel positions, reuse
//! sprites smoothly across fractional scales (including 1.15x) with exact glass shapes and
//! zero stale pixels, and repaint pixel-identically once settled.

use crate::{
    bars::Bars,
    frame::{self, Inputs},
    slide_fixture::Slide,
    sprites::{Sprites, sprite_rect},
    toast::Stack,
};
use stilra_ui::{Rect, Scale, Shapes};

fn all_whole_pixels(stack: &Stack, scale: Scale) -> bool {
    let whole = |logical: i32| (i64::from(logical) * i64::from(scale.units())) % 120 == 0;

    stack
        .cards
        .iter()
        .all(|card| whole(card.area.x) && whole(card.area.y))
}

fn assert_clean_exterior(
    pixels: &[u32],
    stride: usize,
    scale: Scale,
    stack: &Stack,
    fills: &[Rect],
    fading_fills: &[Rect],
) {
    let rows = pixels.len() / stride.max(1);
    let mut allowed: Vec<Rect> = stack
        .cards
        .iter()
        .filter(|card| card.alpha > 0)
        .map(|card| sprite_rect(card.area, scale).union(card.area.scaled(scale)))
        .collect();
    allowed.extend(
        fills
            .iter()
            .chain(fading_fills)
            .map(|fill| fill.inset(-2).scaled(scale)),
    );

    for y in 0..rows {
        for x in 0..stride {
            let pixel = pixels[y * stride + x];

            if pixel != 0 {
                let inside = allowed.iter().any(|rect| rect.contains(x as i32, y as i32));
                assert!(inside, "stale pixel {pixel:#x} at ({x}, {y})");
            }
        }
    }
}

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

        if all_whole_pixels(&stack, scale) {
            assert!(repaint == copy, "frame {index} at {units}/120 differs");
        } else {
            assert_clean_exterior(&copy, stride, scale, &stack, &fills, &fading_fills);
        }

        assert_eq!(glass.0, glass.1, "glass of frame {index} at {units}/120");
        copied += usize::from(reused);
    }

    // Once settled (`sprites = None`), the resting frame must match a full repaint exactly.
    let settled = slide.placed(60);
    let now = std::time::Instant::now();
    let (fills, fading_fills) = (
        settled.timer_fills(&slide.history, now),
        settled.fading_fills(&slide.history, now),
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
    plain.begin_frost(true);
    frame::paint(
        (&mut slide.text, &theme, &mut plain),
        &mut repaint,
        (area, scale, stride),
        (&settled, &mut bars, None),
        &inputs,
    );
    sprites.clear();
    assert!(sprites.is_empty());
    cached.begin_frost(true);
    frame::paint(
        (&mut slide.text, &theme, &mut cached),
        &mut copy,
        (area, scale, stride),
        (&settled, &mut copied_bars, None),
        &inputs,
    );
    assert!(repaint == copy, "settled frame at {units}/120 differs");

    copied
}

#[test]
fn copied_cards_match_a_repaint_at_every_scale() {
    for units in [120, 138, 150, 180, 240] {
        let (arrival, dismissal) = (
            frames(Slide::arrival(), units),
            frames(Slide::dismissal(), units),
        );
        frames(Slide::crossing(), units);

        assert!(
            arrival > 20 && dismissal > 20,
            "{arrival} {dismissal} at {units}"
        );
    }
}
