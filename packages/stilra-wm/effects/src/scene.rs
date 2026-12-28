use wm_core_api::{layout::Rect, workspace::FloatingStack};

/// Owners drawn lifted at once (the hovered window and those still fading
/// out) and the highest peek rank: lifted windows draw above every window.
pub const LIFT_MAX: u8 = 4;

/// Where a surface sits in the paint order. Implemented by the root's
/// surface type; the getters are plain field reads, inlined into the
/// per-surface loops.
pub trait Stacked {
    /// Stacking layer: background -2, bottom -1, windows 0, top 1, overlay 2.
    fn stack(&self) -> i8;
    /// The floating window this surface belongs to, if it floats.
    fn stack_root(&self) -> Option<u32>;
    /// Peek rank, 0 when not lifted.
    fn lift(&self) -> u8;
}

pub struct Scene<'a, S, M> {
    pub surfaces: &'a [S],
    pub model: &'a M,
    pub bounds: Rect,
    pub background: [u8; 4],
}

impl<S, M> Clone for Scene<'_, S, M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S, M> Copy for Scene<'_, S, M> {}

impl<'a, S: Stacked, M: FloatingStack> Scene<'a, S, M> {
    pub fn layer(self, layer: i8) -> impl Iterator<Item = &'a S> {
        self.paint_stage(layer, false)
    }

    /// With a preview, split the normal window layer at the floating stack.
    pub fn paint_stage(self, layer: i8, split: bool) -> impl Iterator<Item = &'a S> {
        let target = if split && layer > 1 { layer - 1 } else { layer };
        let wants_stack = layer == i8::from(split);
        let skip_windows = self.surfaces.is_empty() || (split && layer == 1);
        let full = Span::full(self.surfaces.len());
        let (phase, floats, lifted, lift_high) = if !skip_windows {
            (
                Phase::Windows(0),
                Span::EMPTY,
                Span::EMPTY,
                if wants_stack { 0 } else { u8::MAX },
            )
        } else if wants_stack && !self.surfaces.is_empty() {
            (Phase::Floats(None, 0), full, full, u8::MAX)
        } else {
            (Phase::Done, Span::EMPTY, Span::EMPTY, u8::MAX)
        };
        StageIter {
            surfaces: self.surfaces,
            stack: wants_stack.then(|| self.model.stack()),
            target,
            phase,
            end: self.surfaces.len(),
            lift_high,
            floats,
            lifted,
            layers: None,
        }
    }

    pub fn ordered(self) -> impl Iterator<Item = &'a S> {
        self.ordered_iter()
    }

    /// Indices into `self.surfaces` in the exact same paint order as [`Self::ordered`].
    pub fn ordered_indices(self) -> impl Iterator<Item = usize> + 'a
    where
        M: 'a,
    {
        OrderedIndices(self.ordered_iter())
    }

    fn ordered_iter(self) -> StageIter<'a, S, impl Iterator<Item = u32> + 'a>
    where
        M: 'a,
    {
        let phase = if self.surfaces.is_empty() {
            Phase::Done
        } else {
            Phase::Windows(0)
        };
        StageIter {
            surfaces: self.surfaces,
            stack: Some(self.model.stack()),
            target: -2,
            phase,
            end: self.surfaces.len(),
            lift_high: 0,
            floats: Span::EMPTY,
            lifted: Span::EMPTY,
            layers: Some([Span::EMPTY; 6]),
        }
    }
}

/// Half-open index span `[start, end)` into `surfaces` (empty when `start >= end`).
#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}

impl Span {
    const EMPTY: Self = Self {
        start: usize::MAX,
        end: 0,
    };

    const fn full(len: usize) -> Self {
        if len == 0 {
            Self::EMPTY
        } else {
            Self { start: 0, end: len }
        }
    }

    #[inline]
    fn include(&mut self, index: usize) {
        if index < self.start {
            self.start = index;
        }
        self.end = index + 1;
    }

    #[inline]
    fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

enum Phase {
    Windows(usize),
    Floats(Option<u32>, usize),
    Lifted(u8, usize),
    Done,
}

// PERF: P-stage-span — capture tight `[start, end)` index bounds per layer, float,
// and lift during the first pass so later layers and float/lift passes skip empty
// prefixes/suffixes with zero heap allocations; see `ordered_uses_tight_layer_and_float_bounds`.
struct StageIter<'a, S, I> {
    surfaces: &'a [S],
    stack: Option<I>,
    target: i8,
    phase: Phase,
    /// Exclusive upper index for the current `Phase::Windows` pass.
    end: usize,
    /// `u8::MAX` means not yet computed (used when `paint_stage` skips the window pass).
    lift_high: u8,
    /// Index span containing any floating surfaces (`stack_root().is_some()`).
    floats: Span,
    /// Index span containing any lifted surfaces (`lift() != 0`).
    lifted: Span,
    /// When iterating `ordered()`: per-layer `[start, end)` spans for layers `-2..=3`.
    layers: Option<[Span; 6]>,
}

impl<'a, S: Stacked, I: Iterator<Item = u32>> StageIter<'a, S, I> {
    fn enter_stack(&mut self) {
        if self.floats.is_empty() {
            self.enter_lifted();
        } else {
            self.phase = Phase::Floats(None, self.floats.start);
        }
    }

    fn enter_lifted(&mut self) {
        if self.lift_high == u8::MAX {
            let mut lifted = Span::EMPTY;
            let mut high = 0u8;
            for (idx, surface) in self.surfaces.iter().enumerate() {
                let lift = surface.lift();
                if lift != 0 {
                    lifted.include(idx);
                    high = high.max(lift.min(LIFT_MAX));
                }
            }
            self.lifted = lifted;
            self.lift_high = high;
        }
        if self.lift_high == 0 || self.lifted.is_empty() {
            self.advance_layer();
        } else {
            self.phase = Phase::Lifted(1, self.lifted.start);
        }
    }

    fn advance_layer(&mut self) {
        let Some(layers) = self.layers else {
            self.phase = Phase::Done;
            return;
        };
        while self.target < 3 {
            self.target += 1;
            let span = layers[(self.target + 2) as usize];
            if !span.is_empty() {
                self.end = span.end;
                self.phase = Phase::Windows(span.start);
                return;
            }
            if self.target == 0 {
                self.enter_stack();
                return;
            }
        }
        self.phase = Phase::Done;
    }

    fn next_window(&mut self, index: &mut usize) -> Option<usize> {
        let first_scan = self.layers.is_some() && self.target == -2;
        let collect = self.stack.is_some() && (self.layers.is_none() || self.target == -2);
        let limit = self.end;
        while *index < limit {
            let pos = *index;
            let surface = &self.surfaces[pos];
            *index = pos + 1;
            let lift = surface.lift();
            if lift != 0 {
                if collect && self.lift_high != u8::MAX {
                    self.lifted.include(pos);
                    self.lift_high = self.lift_high.max(lift.min(LIFT_MAX));
                }
                continue;
            }
            if surface.stack_root().is_some() {
                if collect {
                    self.floats.include(pos);
                }
                continue;
            }
            let stack = surface.stack();
            if first_scan
                && (-2..=3).contains(&stack)
                && let Some(layers) = &mut self.layers
            {
                layers[(stack + 2) as usize].include(pos);
            }
            if stack == self.target {
                return Some(pos);
            }
        }
        None
    }

    fn next_index(&mut self) -> Option<usize> {
        loop {
            match &mut self.phase {
                Phase::Windows(index) => {
                    let mut pos = *index;
                    if let Some(found) = self.next_window(&mut pos) {
                        self.phase = Phase::Windows(pos);
                        return Some(found);
                    }
                    if self.stack.is_some() && (self.layers.is_none() || self.target == 0) {
                        self.enter_stack();
                    } else {
                        self.advance_layer();
                    }
                }
                Phase::Floats(current, index) => {
                    let id = match *current {
                        Some(id) => id,
                        None => match self.stack.as_mut().and_then(Iterator::next) {
                            Some(id) => {
                                (*current, *index) = (Some(id), self.floats.start);
                                id
                            }
                            None => {
                                self.enter_lifted();
                                continue;
                            }
                        },
                    };
                    let end = self.floats.end;
                    while *index < end {
                        let pos = *index;
                        let surface = &self.surfaces[pos];
                        *index = pos + 1;
                        if surface.stack_root() == Some(id) && surface.lift() == 0 {
                            return Some(pos);
                        }
                    }
                    *current = None;
                }
                Phase::Lifted(rank, index) => {
                    let want = *rank;
                    let end = self.lifted.end;
                    while *index < end {
                        let pos = *index;
                        let surface = &self.surfaces[pos];
                        *index = pos + 1;
                        if surface.lift() == want {
                            return Some(pos);
                        }
                    }
                    if want < self.lift_high {
                        (*rank, *index) = (want + 1, self.lifted.start);
                    } else {
                        self.advance_layer();
                    }
                }
                Phase::Done => return None,
            }
        }
    }
}

impl<'a, S: Stacked, I: Iterator<Item = u32>> Iterator for StageIter<'a, S, I> {
    type Item = &'a S;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_index().map(|pos| &self.surfaces[pos])
    }
}

struct OrderedIndices<'a, S, I>(StageIter<'a, S, I>);

impl<S: Stacked, I: Iterator<Item = u32>> Iterator for OrderedIndices<'_, S, I> {
    type Item = usize;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next_index()
    }
}

#[cfg(test)]
mod tests;
