//! Incremental repaint for widgets arranged in vertical strips.

use crate::{Damage, Rect, Scale};
use std::ops::Range;

/// A widget's stable identity, appearance and complete painted bounds. Include
/// focus rings and other decoration in the bounds. Use empty bounds when hidden.
///
/// ```text
/// use stilra_ui_core::{Rect, retained::Widget};
/// let label = Widget::new("clock", "12:00", Rect::new(0, 0, 72, 32));
/// assert!(label.same_pixels(&label));
/// ```
pub struct Widget<Id, Appearance> {
    pub id: Id,
    pub appearance: Appearance,
    pub bounds: Rect,
}

impl<Id: PartialEq, Appearance: PartialEq> Widget<Id, Appearance> {
    pub fn new(id: Id, appearance: Appearance, bounds: Rect) -> Self {
        Self {
            id,
            appearance,
            bounds,
        }
    }

    /// True if only the vertical position may have changed.
    pub fn same_pixels(&self, next: &Self) -> bool {
        self.id == next.id
            && self.appearance == next.appearance
            && self.bounds.x == next.bounds.x
            && self.bounds.width == next.bounds.width
            && self.bounds.height == next.bounds.height
    }
}

/// Diff two widget layouts against a tightly packed pixel buffer. Repaint the
/// returned clips using the current layout, then submit those clips and the
/// moved damage. Use the same instance across updates queued before a paint.
///
/// ```text
/// use stilra_ui_core::{Rect, Scale, retained::{Repaint, Widget}};
/// let mut pixels = vec![0; 320 * 240];
/// let mut repaint = Repaint::default();
/// repaint.configure(320, 240, Scale::ONE, 0);
/// let label = Widget::new("clock", "12:00", Rect::new(0, 20, 72, 32));
/// repaint.layout(&mut pixels, &[], &[label], |_| true, |_| {});
/// assert_eq!(repaint.clips().next(), Some(Rect::new(0, 0, 320, 240)));
/// ```
#[derive(Default)]
pub struct Repaint {
    frame: (i32, i32, Scale, u64),
    strip: Rect,
    exposed: Vec<Rect>,
    pending: Vec<Rect>,
    copies: RowCopies,
    moved: Damage,
    full: bool,
}

impl Repaint {
    /// Opts in to row copies inside a strip whose background is vertically
    /// invariant. Other widgets drawn in the strip must be declared in the layout.
    /// With the default empty strip, layout edits only produce repaint clips.
    pub fn with_copy_strip(mut self, strip: Rect) -> Self {
        self.strip = strip;
        self
    }

    /// Invalidates the frame on size, scale or appearance revision change.
    pub fn configure(&mut self, width: i32, height: i32, scale: Scale, revision: u64) {
        let frame = (width, height, scale, revision);

        if self.frame != frame {
            self.frame = frame;
            self.clear();
            self.full = true;
        }
    }

    /// Moves clean unchanged rows and reports the indices of dirty new widgets.
    /// IDs must be unique within each layout. A false `clean` result means the
    /// old pixels for that widget are already awaiting repaint. Paint each
    /// reported widget's full bounds and keep those widgets dirty until painted.
    pub fn layout<Id: PartialEq, Appearance: PartialEq>(
        &mut self,
        pixels: &mut [u32],
        old: &[Widget<Id, Appearance>],
        next: &[Widget<Id, Appearance>],
        clean: impl Fn(usize) -> bool,
        mut dirty: impl FnMut(usize),
    ) {
        static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let _layout = stilra_trace::profile::span!("layout");
        stilra_trace::profile::phase_once("startup:first-layout", &SEEN);

        if self.full {
            return;
        }

        let (width, height, scale, _) = self.frame;
        let stride = scale.physical(width) as usize;
        let physical_height = scale.physical(height) as usize;
        let frame = Rect::new(0, 0, width, height);
        let copy_strip = self.strip.intersection(frame);
        let strip = copy_strip.scaled(scale);
        let mut copies = std::mem::take(&mut self.copies);
        copies.clear();
        let mut pending = std::mem::take(&mut self.pending);
        pending.clear();
        pending.extend_from_slice(&self.exposed);

        for before in old {
            if !before.bounds.is_empty()
                && !next
                    .iter()
                    .any(|after| before.same_pixels(after) && before.bounds == after.bounds)
            {
                self.expose(before.bounds);
            }
        }

        for (index, after) in next.iter().enumerate() {
            if after.bounds.is_empty() {
                continue;
            }

            let previous = old.iter().position(|before| before.id == after.id);

            if let Some(previous) = previous.filter(|&i| old[i].same_pixels(after)) {
                let source = old[previous].bounds;
                let target = after.bounds;

                if source == target {
                    if !clean(previous) {
                        dirty(index);
                    }

                    continue;
                }

                if clean(previous)
                    && inside(source, copy_strip)
                    && inside(target, copy_strip)
                    && !pending.iter().any(|&clip| {
                        Rect::new(copy_strip.x, source.y, copy_strip.width, source.height)
                            .intersects(clip)
                    })
                    && isolated(old, previous, copy_strip)
                    && isolated(next, index, copy_strip)
                    && (i64::from(target.y - source.y) * i64::from(scale.units())) % 120 == 0
                {
                    copies.add(
                        scale.physical(source.y) as usize,
                        rows(target.scaled(scale), physical_height as i32),
                        physical_height,
                    );
                    let band = Rect::new(copy_strip.x, target.y, copy_strip.width, target.height);
                    self.cover(band);
                    self.moved.add(band);
                    continue;
                }
            }

            dirty(index);
            self.cover(after.bounds);
        }

        copies.apply(pixels, stride, strip.x as usize..strip.right() as usize);
        self.pending = pending;
        self.copies = copies;
    }

    /// Clips to clear and paint for exposed pixels and invalidated frames.
    pub fn clips(&self) -> impl Iterator<Item = Rect> + '_ {
        let (width, height, _, _) = self.frame;
        let full = self.full.then_some(Rect::new(0, 0, width, height));

        full.into_iter().chain(self.exposed.iter().copied())
    }

    /// Marks an additional region for a clipped repaint.
    pub fn expose(&mut self, rect: Rect) {
        let (width, height, _, _) = self.frame;
        let rect = rect.intersection(Rect::new(0, 0, width, height));

        if !self.full && !rect.is_empty() && !self.exposed.contains(&rect) {
            self.exposed.push(rect);
        }
    }

    fn cover(&mut self, rect: Rect) {
        for index in (0..self.exposed.len()).rev() {
            let old = self.exposed[index];
            let overlap = old.intersection(rect);

            if overlap.is_empty() {
                continue;
            }

            self.exposed.swap_remove(index);

            for gap in [
                Rect::from_edges(old.x, old.y, old.right(), overlap.y),
                Rect::from_edges(old.x, overlap.bottom(), old.right(), old.bottom()),
                Rect::from_edges(old.x, overlap.y, overlap.x, overlap.bottom()),
                Rect::from_edges(overlap.right(), overlap.y, old.right(), overlap.bottom()),
            ] {
                if !gap.is_empty() {
                    self.exposed.push(gap);
                }
            }
        }
    }

    pub fn moved(&self) -> Damage {
        self.moved
    }

    /// Acknowledges a completed paint. Retains the configured frame.
    pub fn clear(&mut self) {
        self.exposed.clear();
        self.moved.clear();
        self.full = false;
    }
}

fn inside(rect: Rect, outer: Rect) -> bool {
    rect.x >= outer.x
        && rect.right() <= outer.right()
        && rect.y >= outer.y
        && rect.bottom() <= outer.bottom()
}

fn isolated<Id, Appearance>(layout: &[Widget<Id, Appearance>], index: usize, strip: Rect) -> bool {
    let rect = layout[index].bounds;
    let band = Rect::new(strip.x, rect.y, strip.width, rect.height);

    layout.iter().enumerate().all(|(other, widget)| {
        other == index || widget.bounds.is_empty() || !band.intersects(widget.bounds)
    })
}

fn rows(rect: Rect, height: i32) -> Range<usize> {
    rect.y.clamp(0, height) as usize..rect.bottom().clamp(0, height) as usize
}

/// Each reused row has exactly one source and destination. Follow chains from
/// their free ends and save one row to break a cycle when widgets reorder.
#[derive(Default)]
struct RowCopies {
    from: Vec<Option<usize>>,
    source: Vec<bool>,
    saved: Vec<u32>,
}

impl RowCopies {
    fn clear(&mut self) {
        self.from.clear();
        self.source.clear();
        self.saved.clear();
    }

    fn add(&mut self, start: usize, targets: Range<usize>, height: usize) {
        self.from.resize(height, None);
        self.source.resize(height, false);

        for (target, source) in targets.zip(start..) {
            self.from[target] = Some(source);
            self.source[source] = true;
        }
    }

    fn apply(&mut self, pixels: &mut [u32], stride: usize, columns: Range<usize>) {
        for start in 0..self.from.len() {
            if !self.source[start] {
                self.follow(pixels, start, stride, &columns, &[]);
            }
        }

        let mut saved = std::mem::take(&mut self.saved);

        for start in 0..self.from.len() {
            if self.from[start].is_some() {
                saved.clear();
                let offset = start * stride;
                saved.extend_from_slice(&pixels[offset + columns.start..offset + columns.end]);
                self.follow(pixels, start, stride, &columns, &saved);
            }
        }

        self.saved = saved;
    }

    fn follow(
        &mut self,
        pixels: &mut [u32],
        start: usize,
        stride: usize,
        columns: &Range<usize>,
        saved: &[u32],
    ) {
        let mut target = start;
        let width = columns.len();

        while let Some(source) = self.from[target].take() {
            let destination = target * stride + columns.start;

            if source == start {
                pixels[destination..destination + width].copy_from_slice(saved);
                break;
            }

            let first = source * stride + columns.start;
            pixels.copy_within(first..first + width, destination);
            target = source;
        }
    }
}
