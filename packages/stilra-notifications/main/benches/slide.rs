//! Toast CPU per animated frame, stepped at 60 Hz: a new card slides in and pushes two cards
//! down, a dismissed middle card fades while the one below closes the gap, and a new card
//! crosses two that fade out. Each case is
//! painted afresh every frame (`repaint`) and with cards copied from their first paint
//! (`copy`, the product path). The time covers `FRAMES` frames; divide for one.
//! Run with `just bench stilra-notifications-daemon`.
#![allow(
    dead_code,
    reason = "the bench includes daemon modules and uses only the paint path"
)]

#[path = "../src/bars.rs"]
mod bars;
#[path = "../src/body.rs"]
mod body;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/frame.rs"]
mod frame;
#[path = "../src/motion/mod.rs"]
mod motion;
#[path = "../src/overlaps.rs"]
mod overlaps;
#[path = "../src/reply.rs"]
mod reply;
#[path = "../src/slide_fixture.rs"]
mod slide_fixture;
#[path = "../src/sprites/mod.rs"]
mod sprites;
#[path = "../src/stack_paint.rs"]
mod stack_paint;
#[path = "../src/toast.rs"]
mod toast;
#[path = "../src/toast_actions.rs"]
mod toast_actions;

use slide_fixture::Slide;
use stilra_microbench::Bench;
use stilra_ui::{Rect, Scale, Shapes};

const FRAMES: u64 = 18;

fn main() {
    let mut bench = Bench::from_args();
    let now = std::time::Instant::now();

    for (name, make) in [
        ("enter", Slide::arrival as fn() -> Slide),
        ("dismiss", Slide::dismissal),
        ("cross", Slide::crossing),
    ] {
        for units in [120, 240] {
            for copy in [false, true] {
                let mut slide = make();
                let scale = Scale::from_units(units);
                let area = Rect::new(0, 0, slide.stack.width, slide.height);
                let stride = scale.physical(area.width) as usize;
                let mut pixels = vec![0; stride * scale.physical(area.height) as usize];
                let (mut shapes, mut bars) = (Shapes::default(), bars::Bars::default());
                let mut sprites = sprites::Sprites::default();
                let theme = slide.config.theme.clone();
                let stacks: Vec<_> = (0..FRAMES).map(|index| slide.placed(index)).collect();
                let path = if copy { "copy" } else { "repaint" };

                bench.run(
                    &format!("slide/{name}-{FRAMES}-frames-{}x-{path}", units / 120),
                    || {
                        sprites.clear();
                        for stack in &stacks {
                            let fills = stack.timer_fills(&slide.history, now);
                            let fading_fills = stack.fading_fills(&slide.history, now);
                            let inputs = frame::Inputs {
                                history: &slide.history,
                                pointer: &slide.pointer,
                                tint: &slide.tint,
                                focus: &slide.focus,
                                reply: &slide.reply,
                                fills: &fills,
                                fading_fills: &fading_fills,
                            };
                            shapes.begin_frost(true);
                            frame::paint(
                                (&mut slide.text, &theme, &mut shapes),
                                &mut pixels,
                                (area, scale, stride),
                                (stack, &mut bars, copy.then_some(&mut sprites)),
                                &inputs,
                            );
                        }
                    },
                );
            }
        }
    }
}
