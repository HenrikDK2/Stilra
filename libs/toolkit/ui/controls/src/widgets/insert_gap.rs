use crate::Rect;

const FRAME_NS: u64 = 8_333_333;
const DURATION_NS: u64 = 150_000_000;
const SETTLE_NS: u64 = 66_666_664;

/// Frame-sampled offsets for insertion into a vertical list with a fixed tile pitch.
/// ```text
/// use stilra_ui_controls::widgets::InsertGap;
/// let mut gap = InsertGap::default();
/// gap.target(3, 52, Some((1, None)), 0, true);
/// assert!(gap.advance(40_000_000).is_some());
/// assert!(gap.offset(1) > 0);
/// ```
#[derive(Default)]
pub struct InsertGap {
    offsets: Vec<Offset>,
    slot: Option<usize>,
    source: Option<usize>,
    start: u64,
    duration: u64,
    phase: f32,
    settling: Option<u64>,
    settle_scale: f32,
}

#[derive(Clone, Copy, Default)]
struct Offset {
    from: i32,
    previous: i32,
    current: i32,
    to: i32,
}

impl InsertGap {
    /// Retarget from the last displayed position, excluding a dragged list item.
    pub fn target(
        &mut self,
        count: usize,
        pitch: i32,
        insertion: Option<(usize, Option<usize>)>,
        now: u64,
        animate: bool,
    ) {
        let (slot, source) = insertion.map_or((None, None), |(slot, source)| (Some(slot), source));

        if self.slot == slot && self.source == source && self.offsets.len() == count {
            return;
        }

        self.offsets.resize(count, Offset::default());
        self.slot = slot;
        self.source = source;
        self.start = now;
        self.duration = if animate { DURATION_NS } else { 0 };
        self.settling = None;
        self.settle_scale = 1.0;

        if self.slot.is_none() {
            self.phase = 0.0;
        }

        for (index, offset) in self.offsets.iter_mut().enumerate() {
            let compact = index - usize::from(source.is_some_and(|source| source < index));
            let shifted = compact + usize::from(slot.is_some_and(|slot| slot <= compact));
            offset.from = offset.current;
            offset.to = (shifted as i32 - index as i32) * pitch;
        }
    }

    /// Settles a fully opened ghost into its final size after release.
    pub fn settle(&mut self, now: u64) {
        if self.slot.is_some() && self.duration > 0 && self.phase >= 1.0 {
            self.settling = Some(now);
        }
    }

    /// Samples positions and returns a deadline only while work remains.
    pub fn advance(&mut self, now: u64) -> Option<u64> {
        let elapsed = now.saturating_sub(self.start);
        let moving = elapsed < self.duration;

        let phase = if moving {
            let linear = elapsed as f32 / self.duration as f32;
            1.0 - (1.0 - linear).powi(2)
        } else {
            1.0
        };
        self.phase = phase;

        for offset in &mut self.offsets {
            offset.previous = offset.current;
            offset.current =
                offset.from + ((offset.to - offset.from) as f32 * phase).round() as i32;
        }

        let changed = self.offsets.iter().any(|offset| offset.from != offset.to);
        let next = (moving && (self.slot.is_some() || changed)).then(|| {
            let frame = self.start + (elapsed / FRAME_NS + 1) * FRAME_NS;
            frame.min(self.start + self.duration)
        });

        if let Some(start) = self.settling {
            let elapsed = now.saturating_sub(start);

            if elapsed < SETTLE_NS {
                self.settle_scale = 0.84 + 0.16 * elapsed as f32 / SETTLE_NS as f32;
                let frame = start + (elapsed / FRAME_NS + 1) * FRAME_NS;
                return Some(frame.min(start + SETTLE_NS));
            }

            self.settling = None;
            self.settle_scale = 1.0;
        }

        next
    }

    pub fn offset(&self, index: usize) -> i32 {
        self.offsets.get(index).map_or(0, |offset| offset.current)
    }

    pub fn source(&self) -> Option<usize> {
        self.source
    }

    pub fn previous(&self, index: usize) -> i32 {
        self.offsets.get(index).map_or(0, |offset| offset.previous)
    }

    pub fn idle(&self) -> bool {
        self.slot.is_none()
            && self
                .offsets
                .iter()
                .all(|offset| offset.current == 0 && offset.to == 0)
    }

    /// Centers a ghost in the space between the current neighboring tiles.
    pub fn ghost(&self, first: Rect, pitch: i32) -> Option<Rect> {
        let slot = self.slot?;
        let original =
            |index| index + usize::from(self.source.is_some_and(|source| source <= index));
        let edge = |index: usize| first.y + index as i32 * pitch + self.offset(index);
        let target = first.y + slot as i32 * pitch;
        let top = slot
            .checked_sub(1)
            .map_or(target, |previous| edge(original(previous)) + first.height);
        let next = original(slot);

        let bottom = if next < self.offsets.len() {
            edge(next)
        } else {
            target + first.height
        };
        let size = first.height - 12;
        let available = (bottom - top - (pitch - first.height)).clamp(
            0,
            (size as f32 * self.phase * self.settle_scale).round() as i32,
        );

        (available > 0).then(|| {
            Rect::new(
                first.x + (first.width - available) / 2,
                top + (bottom - top - available) / 2,
                available,
                available,
            )
        })
    }
}
