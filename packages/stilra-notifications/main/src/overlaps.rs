//! Repaint of the pixels cards share, so copied cards still blend exactly as painting the
//! whole stack does. Each translucent layer fades before source-over composition.

use crate::{
    frame::Inputs,
    toast::{Card, Stack},
};
use stilra_ui::{Rect, Scale, Shapes, Text, Theme, widgets::Widgets};

/// Scratch for overlap repaints; their glass shapes are dropped, as the copied cards
/// already add them.
#[derive(Default)]
pub struct Overlaps {
    /// Mended opaque overlaps at their physical place, waiting for the opaque copies.
    pending: Vec<(Rect, Vec<u32>)>,
    spare: Vec<Vec<u32>>,
    pub(crate) shapes: Shapes,
}

/// What painting needs besides the pixels.
pub type Context<'a, 'b> = (&'a mut Text, &'a Theme, Scale, &'a Stack, &'a Inputs<'b>);

impl Overlaps {
    /// Start a frame painted with or without frost, as the glass colors depend on it.
    pub fn begin(&mut self, frosting: bool) {
        self.shapes.begin_frost(frosting);
    }

    /// Mend the fading layer where fading cards overlap, after the fading copies and fade.
    pub fn fading(&mut self, context: Context<'_, '_>, pixels: &mut [u32], stride: usize) {
        let (text, theme, scale, stack, inputs) = context;
        let fading = |card: &Card| card.alpha > 0 && card.alpha < 255;

        for region in regions(stack, scale, |card, other| fading(card) && fading(other)) {
            let (at, mut scratch) = self.scratch(region, scale);
            let (_, mut layer) = self.scratch(region, scale);
            for card in stack
                .cards
                .iter()
                .filter(|card| fading(card) && card.area.intersects(region))
            {
                layer.fill(0);
                Widgets::new(text, theme, &mut self.shapes).draw(
                    &mut layer,
                    region,
                    scale,
                    |brush| {
                        paint(brush, stack, inputs, |candidate| candidate.id == card.id);
                        if let Some(timer) = card.timer
                            && let Some(fill) = inputs
                                .fading_fills
                                .iter()
                                .find(|fill| fill.x == timer.x && fill.y == timer.y)
                        {
                            Stack::paint_timers(brush, std::slice::from_ref(fill));
                        }
                    },
                );
                composite(&mut scratch, &layer, card.alpha);
            }

            self.spare.push(layer);
            put(pixels, stride, at, &scratch);
            self.spare.push(scratch);
        }
    }

    /// Paint the opaque cards that overlap a card over the finished fading layer, before
    /// the opaque copies; [`Self::finish`] puts them back after.
    pub fn opaque(&mut self, context: Context<'_, '_>, pixels: &[u32], stride: usize) {
        let (text, theme, scale, stack, inputs) = context;
        for region in regions(stack, scale, under_opaque) {
            let (at, mut scratch) = self.scratch(region, scale);
            take(pixels, stride, at, &mut scratch);
            let mut widgets = Widgets::new(text, theme, &mut self.shapes);
            widgets.draw(&mut scratch, region, scale, |brush| {
                let picked = |card: &Card| card.alpha == 255 && card.area.intersects(region);
                paint(brush, stack, inputs, picked);
            });
            self.pending.push((at, scratch));
        }
    }

    /// Put the mended opaque overlaps over the opaque copies.
    pub fn finish(&mut self, pixels: &mut [u32], stride: usize) {
        for (at, scratch) in self.pending.drain(..) {
            put(pixels, stride, at, &scratch);
            self.spare.push(scratch);
        }
    }

    fn scratch(&mut self, region: Rect, scale: Scale) -> (Rect, Vec<u32>) {
        let at = region.scaled(scale);
        let mut scratch = self.spare.pop().unwrap_or_default();
        scratch.clear();
        scratch.resize(at.width as usize * at.height as usize, 0);
        (at, scratch)
    }
}

/// Pairs of shown cards, at least one opaque, whose overlap is painted over the fading layer.
fn under_opaque(card: &Card, other: &Card) -> bool {
    let shown = |card: &Card| card.alpha > 0;
    shown(card) && shown(other) && (card.alpha == 255 || other.alpha == 255)
}

/// Clear the pixels of a `stride` wide surface that no card copy overwrites, and those
/// read before the opaque copies: bar fills and opaque overlaps. Copies overwrite their
/// whole card, so clearing under them is wasted. With the physical areas the `previous`
/// frame drew on, the rest of the surface is known clear already.
pub fn clear(
    pixels: &mut [u32],
    (stride, scale): (usize, Scale),
    (stack, fills): (&Stack, &[Rect]),
    previous: Option<&[Rect]>,
) {
    let copied: Vec<Rect> = stack
        .cards
        .iter()
        .filter(|card| card.alpha > 0)
        .map(|card| crate::sprites::sprite_rect(card.area, scale))
        .collect();
    let rows = (pixels.len() / stride.max(1)) as i32;
    let width = stride as i32;
    let bounds = copied.iter().chain(previous.unwrap_or_default());
    let mut edges: Vec<i32> = bounds.flat_map(|at| [at.y, at.y + at.height]).collect();
    edges.extend([0, rows]);
    edges.retain(|&y| (0..=rows).contains(&y));
    edges.sort_unstable();
    edges.dedup();
    let within = |at: &&Rect, top: i32| at.y <= top && top < at.y + at.height;
    let span = |at: &Rect| (at.x.clamp(0, width), (at.x + at.width).clamp(0, width));

    // Rows between card edges share their spans to clear.
    for band in edges.windows(2) {
        let (top, bottom) = (band[0], band[1]);
        let mut covered: Vec<_> = copied
            .iter()
            .filter(|at| within(at, top))
            .map(span)
            .collect();
        covered.sort_unstable();
        let mut gaps = Vec::with_capacity(covered.len() + 1);
        let mut x = 0;
        for &(left, right) in &covered {
            if left > x {
                gaps.push((x, left));
            }
            x = x.max(right);
        }
        gaps.push((x, width));
        if let Some(previous) = previous {
            let drawn: Vec<_> = previous
                .iter()
                .filter(|at| within(at, top))
                .map(span)
                .collect();
            gaps = gaps
                .iter()
                .flat_map(|&(left, right)| {
                    drawn
                        .iter()
                        .map(move |&(start, end)| (left.max(start), right.min(end)))
                })
                .collect();
        }
        gaps.retain(|(left, right)| left < right);
        for row in top as usize..bottom as usize {
            let line = &mut pixels[row * stride..(row + 1) * stride];
            for &(left, right) in &gaps {
                line[left as usize..right as usize].fill(0);
            }
        }
    }

    let fills = fills.iter().map(|fill| fill.inset(-2));
    for region in regions(stack, scale, under_opaque).into_iter().chain(fills) {
        for (target, source) in spans(pixels.len(), stride, region.scaled(scale)) {
            pixels[target..target + source.len()].fill(0);
        }
    }
}

/// Overlaps of card pairs `pick` takes, as logical rectangles with physical pixels.
fn regions(stack: &Stack, scale: Scale, pick: impl Fn(&Card, &Card) -> bool) -> Vec<Rect> {
    let mut regions = Vec::new();
    for (index, card) in stack.cards.iter().enumerate() {
        for other in stack.cards[index + 1..]
            .iter()
            .filter(|other| pick(card, other))
        {
            let region = card.area.intersection(other.area);
            if !region.scaled(scale).is_empty() {
                regions.push(region);
            }
        }
    }
    regions
}

fn paint(
    brush: &mut stilra_ui::widgets::Brush,
    stack: &Stack,
    inputs: &Inputs<'_>,
    picked: impl Fn(&Card) -> bool,
) {
    let (pointer, tint) = (inputs.pointer, inputs.tint);
    let (history, focus, reply) = (inputs.history, inputs.focus, inputs.reply);
    stack.paint(brush, history, (pointer, tint), (focus, reply), picked);
}

/// Copy `scratch`, the size of the physical `at`, into the surface, clipped.
fn put(pixels: &mut [u32], stride: usize, at: Rect, scratch: &[u32]) {
    for (target, source) in spans(pixels.len(), stride, at) {
        let span = source.len();
        pixels[target..target + span].copy_from_slice(&scratch[source]);
    }
}

/// Copy the surface under the physical `at` into `scratch`, clipped.
fn take(pixels: &[u32], stride: usize, at: Rect, scratch: &mut [u32]) {
    for (target, source) in spans(pixels.len(), stride, at) {
        let span = source.len();
        scratch[source].copy_from_slice(&pixels[target..target + span]);
    }
}

/// Per visible row of `at`: its surface index and its range in a buffer the size of `at`.
fn spans(
    len: usize,
    stride: usize,
    at: Rect,
) -> impl Iterator<Item = (usize, std::ops::Range<usize>)> {
    let rows = (len / stride.max(1)) as i32;
    let (left, right) = (at.x.max(0), (at.x + at.width).min(stride as i32));
    let width = at.width.max(0) as usize;

    (at.y.max(0)..(at.y + at.height).min(rows))
        .filter(move |_| right > left)
        .map(move |row| {
            let source = (row - at.y) as usize * width + (left - at.x) as usize;
            let target = row as usize * stride + left as usize;
            (target, source..source + (right - left) as usize)
        })
}

fn composite(target: &mut [u32], layer: &[u32], alpha: u8) {
    for (dst, src) in target.iter_mut().zip(layer) {
        let pixel = stilra_sys_pixels::fade::fade_pixel(*src, alpha);
        *dst = stilra_sys_pixels::solid::over_pixel(*dst, pixel, 255 - (pixel >> 24) as u8);
    }
}

#[test]
fn overlapping_half_opacity_cards_preserve_the_lower_layer() {
    let mut pixels = [0];
    composite(&mut pixels, &[0xffff0000], 128);
    composite(&mut pixels, &[0xff0000ff], 128);
    assert_eq!(pixels, [0xc0400080]);
    composite(&mut pixels, &[0xffffffff], 0);
    assert_eq!(pixels, [0xc0400080]);
}
