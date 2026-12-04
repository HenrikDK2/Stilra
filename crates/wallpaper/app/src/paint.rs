//! Draws one transition frame into a buffer slot.

use crate::{
    buffer::Slot,
    damage::{Damage, slide_damage},
    options::Effect,
};

/// Alpha value meaning the new image fully replaces the old one.
pub const ALPHA_OPAQUE: u32 = 256;

/// How far a transition has advanced.
#[derive(Clone, Copy)]
pub struct Progress {
    pub finished: bool,
    /// Columns of the new image revealed, for wipe and slide.
    pub edge: usize,
    /// Fade weight of the new image, 0 to `ALPHA_OPAQUE`.
    pub alpha: u32,
}

impl Progress {
    pub fn new(elapsed: u64, duration: u64, width: usize) -> Self {
        if elapsed >= duration {
            return Self {
                finished: true,
                edge: width,
                alpha: ALPHA_OPAQUE,
            };
        }

        Self {
            finished: false,
            edge: (u128::from(elapsed) * width as u128 / u128::from(duration)) as usize,
            alpha: (u128::from(elapsed) * u128::from(ALPHA_OPAQUE) / u128::from(duration)) as u32,
        }
    }
}

/// Inputs to draw one frame.
pub struct Frame<'a> {
    pub old: Option<&'a [u32]>,
    pub new: &'a [u32],
    pub width: usize,
    pub effect: Effect,
    pub progress: Progress,
    /// Edge reached by the previous frame, zero when the transition starts.
    pub previous_edge: usize,
    /// Every row of both images is one color, so rows can be painted as stripes.
    pub flat_rows: bool,
}

/// Whether every row of both images is a single color.
pub fn rows_are_flat(old: &[u32], new: &[u32], width: usize) -> bool {
    [old, new]
        .iter()
        .all(|image| image.chunks_exact(width).all(row_is_flat))
}

fn row_is_flat(row: &[u32]) -> bool {
    row[1..] == row[..row.len() - 1]
}

/// Draw `frame` into `slot` and return the columns that changed.
pub fn draw(slot: &mut Slot, frame: &Frame) -> Damage {
    match (frame.effect, frame.old) {
        (Effect::Wipe | Effect::Slide, Some(old)) => draw_push(slot, frame, old),
        (Effect::Fade, Some(old)) if !frame.progress.finished => {
            draw_fade(slot, frame, old);
            Damage::full(frame.width)
        }
        _ => {
            let memory = slot.memory.as_mut().expect("released slot has a mapping");
            memory.copy_pixels(0, frame.new);
            Damage::full(frame.width)
        }
    }
}

fn draw_fade(slot: &mut Slot, frame: &Frame, old: &[u32]) {
    let memory = slot.memory.as_mut().expect("released slot has a mapping");

    if frame.flat_rows {
        memory.fade_stripes(old, frame.new, frame.progress.alpha, frame.width);
    } else {
        memory.fade(old, frame.new, frame.progress.alpha);
    }
}

/// Draw a wipe or slide: the new image pushes or uncovers the old one.
fn draw_push(slot: &mut Slot, frame: &Frame, old: &[u32]) -> Damage {
    let width = frame.width;
    let edge = frame.progress.edge;
    let previous_edge = frame.previous_edge;
    let slide = frame.effect == Effect::Slide;

    let mut damage = if slide {
        Damage::none(width)
    } else {
        Damage {
            left: previous_edge,
            right: edge,
        }
    };
    let drawn_edge = slot.edge;
    let memory = slot.memory.as_mut().expect("released slot has a mapping");
    let rows = old.chunks_exact(width).zip(frame.new.chunks_exact(width));

    for (y, (old_row, new_row)) in rows.enumerate() {
        let row_start = y * width;

        if slide && !frame.flat_rows {
            // Every pixel moves, so redraw the whole row.
            memory.copy_pixels(row_start, &old_row[edge..]);
            memory.copy_pixels(row_start + width - edge, &new_row[..edge]);

            if !damage.is_full_row(width) {
                slide_damage(old_row, new_row, previous_edge, edge, &mut damage);
            }

            continue;
        }

        if drawn_edge.is_none() {
            memory.copy_pixels(row_start, old_row);
        }

        if slide {
            if old_row[0] == new_row[0] {
                continue;
            }

            damage = Damage {
                left: width - edge,
                right: width - previous_edge,
            };
        }

        let drawn_from = drawn_edge.unwrap_or(0);

        let strip = if slide {
            width - edge..width - drawn_from
        } else {
            drawn_from..edge
        };
        memory.copy_pixels(row_start + strip.start, &new_row[strip]);
    }

    slot.edge = Some(edge);

    damage
}
