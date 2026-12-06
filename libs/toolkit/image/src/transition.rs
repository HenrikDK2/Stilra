//! Draws one transition frame into a buffer slot.

mod damage;
use damage::{Damage, slide_damage};

/// Effect used to replace one image with another.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    Fade,
    Slide,
    Wipe,
}

/// Animation state shared by all buffer slots showing one transition.
#[derive(Default)]
pub struct Transition {
    started: Option<u64>,
    flat_rows: Option<bool>,
    edge: usize,
}

/// The two image planes and the transition selected for them.
pub struct Slide<'a> {
    pub old: Option<&'a [u32]>,
    pub new: &'a [u32],
    pub width: usize,
    pub effect: Effect,
    pub duration_ns: u64,
}

impl Transition {
    pub fn running(&self) -> bool {
        self.started.is_some()
    }

    /// Paint one released slot, updating its edge history and returning changed columns.
    pub fn paint(
        &mut self,
        slot: (&mut OutputMemory, &mut Option<usize>),
        slide: Slide<'_>,
        now: u64,
    ) -> std::ops::Range<usize> {
        let elapsed = match slide.old {
            Some(_) if slide.effect != Effect::None => now - self.started.unwrap_or(now),
            _ => slide.duration_ns,
        };

        let progress = Progress::new(elapsed, slide.duration_ns, slide.width);

        if let Some(old) = slide.old
            && progress.edge == 0
            && matches!(slide.effect, Effect::Slide | Effect::Wipe)
        {
            let (memory, drawn) = slot;

            if drawn.is_none() {
                memory.copy_pixels(0, old);
                *drawn = Some(0);
            }

            self.started.get_or_insert(now);
            self.edge = 0;
            return 0..0;
        }

        if let Some(old) = slide.old
            && self.flat_rows.is_none()
            && !progress.finished
            && matches!(slide.effect, Effect::Slide | Effect::Fade)
        {
            self.flat_rows = Some(rows_are_flat(old, slide.new, slide.width));
        }

        let frame = Frame {
            old: slide.old,
            new: slide.new,
            width: slide.width,
            effect: slide.effect,
            progress,
            previous_edge: self.started.map_or(0, |_| self.edge),
            flat_rows: self.flat_rows.unwrap_or(false),
        };

        let damage = draw(slot.0, slot.1, &frame);
        self.edge = progress.edge;
        self.started = (!progress.finished).then(|| self.started.unwrap_or(now));

        if progress.finished {
            self.flat_rows = None;
        }

        damage.left..damage.right
    }
}

use stilra_sys::memory::OutputMemory;

/// Alpha value meaning the new image fully replaces the old one.
pub const ALPHA_OPAQUE: u32 = 256;

/// How far a transition has advanced.
#[derive(Clone, Copy)]
struct Progress {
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
struct Frame<'a> {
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
fn rows_are_flat(old: &[u32], new: &[u32], width: usize) -> bool {
    [old, new]
        .iter()
        .all(|image| image.chunks_exact(width).all(row_is_flat))
}

fn row_is_flat(row: &[u32]) -> bool {
    row[1..] == row[..row.len() - 1]
}

/// Draw into the slot, tracking the last column it showed during a transition.
fn draw(memory: &mut OutputMemory, drawn: &mut Option<usize>, frame: &Frame) -> Damage {
    match (frame.effect, frame.old) {
        (Effect::Wipe | Effect::Slide, Some(old)) => draw_push(memory, drawn, frame, old),
        (Effect::Fade, Some(old)) if !frame.progress.finished => {
            draw_fade(memory, frame, old);
            Damage::full(frame.width)
        }
        _ => {
            memory.copy_pixels(0, frame.new);
            Damage::full(frame.width)
        }
    }
}

fn draw_fade(memory: &mut OutputMemory, frame: &Frame, old: &[u32]) {
    if frame.flat_rows {
        memory.fade_stripes(old, frame.new, frame.progress.alpha, frame.width);
    } else {
        memory.fade(old, frame.new, frame.progress.alpha);
    }
}

/// Draw a wipe or slide: the new image pushes or uncovers the old one.
fn draw_push(
    memory: &mut OutputMemory,
    drawn: &mut Option<usize>,
    frame: &Frame,
    old: &[u32],
) -> Damage {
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
    let drawn_edge = *drawn;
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

    *drawn = Some(edge);

    damage
}
