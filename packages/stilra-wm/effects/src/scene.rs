use wm_core::{focus::Desktop, layout::Rect};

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

pub struct Scene<'a, S> {
    pub surfaces: &'a [S],
    pub model: &'a Desktop,
    pub bounds: Rect,
    pub background: [u8; 4],
}

impl<S> Clone for Scene<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for Scene<'_, S> {}

impl<'a, S: Stacked> Scene<'a, S> {
    pub fn layer(self, layer: i8) -> impl Iterator<Item = &'a S> {
        self.paint_stage(layer, false)
    }

    /// With a preview, split the normal window layer at the floating stack.
    pub fn paint_stage(self, layer: i8, split: bool) -> impl Iterator<Item = &'a S> {
        let target = if split && layer > 1 { layer - 1 } else { layer };
        let wants_stack = layer == i8::from(split);
        let skip_windows = self.surfaces.is_empty() || (split && layer == 1);
        let phase = if !skip_windows {
            Phase::Windows(0)
        } else if wants_stack && !self.surfaces.is_empty() {
            Phase::Floats(None, 0)
        } else {
            Phase::Done
        };
        StageIter {
            surfaces: self.surfaces,
            stack: wants_stack.then(|| self.model.stack()),
            target,
            phase,
            lift_high: if wants_stack && !skip_windows {
                0
            } else {
                u8::MAX
            },
            scan: None,
        }
    }

    pub fn ordered(self) -> impl Iterator<Item = &'a S> {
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
            lift_high: 0,
            scan: Some((0, false)),
        }
    }
}

enum Phase {
    Windows(usize),
    Floats(Option<u32>, usize),
    Lifted(u8, usize),
    Done,
}

struct StageIter<'a, S, I> {
    surfaces: &'a [S],
    stack: Option<I>,
    target: i8,
    phase: Phase,
    /// `u8::MAX` means not yet computed (used when `paint_stage` skips the window pass).
    lift_high: u8,
    /// When iterating `ordered()`: `(layer_bitmask, has_floats)` captured during layer `-2`.
    scan: Option<(u8, bool)>,
}

impl<'a, S: Stacked, I: Iterator<Item = u32>> StageIter<'a, S, I> {
    fn enter_stack(&mut self) {
        if self.scan.is_some_and(|(_, has_floats)| !has_floats) {
            self.enter_lifted();
        } else {
            self.phase = Phase::Floats(None, 0);
        }
    }

    fn enter_lifted(&mut self) {
        if self.lift_high == u8::MAX {
            self.lift_high = self
                .surfaces
                .iter()
                .map(Stacked::lift)
                .max()
                .unwrap_or(0)
                .min(LIFT_MAX);
        }
        if self.lift_high == 0 {
            self.advance_layer();
        } else {
            self.phase = Phase::Lifted(1, 0);
        }
    }

    fn advance_layer(&mut self) {
        let Some((mask, _)) = self.scan else {
            self.phase = Phase::Done;
            return;
        };
        while self.target < 3 {
            self.target += 1;
            if mask & (1u8 << (self.target + 2)) != 0 {
                self.phase = Phase::Windows(0);
                return;
            }
            if self.target == 0 {
                self.enter_stack();
                return;
            }
        }
        self.phase = Phase::Done;
    }

    fn next_window(&mut self, index: &mut usize) -> Option<&'a S> {
        let collect = self.stack.is_some() && (self.scan.is_none() || self.target == -2);
        while *index < self.surfaces.len() {
            let surface = &self.surfaces[*index];
            *index += 1;
            let lift = surface.lift();
            if lift != 0 {
                if collect && self.lift_high != u8::MAX {
                    self.lift_high = self.lift_high.max(lift.min(LIFT_MAX));
                }
                continue;
            }
            if surface.stack_root().is_some() {
                if self.target == -2
                    && let Some((_, has_floats)) = &mut self.scan
                {
                    *has_floats = true;
                }
                continue;
            }
            let stack = surface.stack();
            if self.target == -2
                && (-2..=3).contains(&stack)
                && let Some((mask, _)) = &mut self.scan
            {
                *mask |= 1u8 << (stack + 2);
            }
            if stack == self.target {
                return Some(surface);
            }
        }
        None
    }
}

impl<'a, S: Stacked, I: Iterator<Item = u32>> Iterator for StageIter<'a, S, I> {
    type Item = &'a S;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match &mut self.phase {
                Phase::Windows(index) => {
                    let mut pos = *index;
                    if let Some(surface) = self.next_window(&mut pos) {
                        self.phase = Phase::Windows(pos);
                        return Some(surface);
                    }
                    if self.stack.is_some() && (self.scan.is_none() || self.target == 0) {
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
                                (*current, *index) = (Some(id), 0);
                                id
                            }
                            None => {
                                self.enter_lifted();
                                continue;
                            }
                        },
                    };
                    while *index < self.surfaces.len() {
                        let surface = &self.surfaces[*index];
                        *index += 1;
                        if surface.stack_root() == Some(id) && surface.lift() == 0 {
                            return Some(surface);
                        }
                    }
                    *current = None;
                }
                Phase::Lifted(rank, index) => {
                    let want = *rank;
                    while *index < self.surfaces.len() {
                        let surface = &self.surfaces[*index];
                        *index += 1;
                        if surface.lift() == want {
                            return Some(surface);
                        }
                    }
                    if want < self.lift_high {
                        (*rank, *index) = (want + 1, 0);
                    } else {
                        self.advance_layer();
                    }
                }
                Phase::Done => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Item(u32, i8, Option<u32>, u8);
    impl Stacked for Item {
        fn stack(&self) -> i8 {
            self.1
        }
        fn stack_root(&self) -> Option<u32> {
            self.2
        }
        fn lift(&self) -> u8 {
            self.3
        }
    }

    fn ref_stage(scene: Scene<'_, Item>, layer: i8, split: bool) -> Vec<u32> {
        let take = if split && layer == 1 {
            0
        } else {
            scene.surfaces.len()
        };
        let want = if split && layer > 1 { layer - 1 } else { layer };
        let windows = scene
            .surfaces
            .iter()
            .take(take)
            .filter(|s| s.1 == want && s.2.is_none() && s.3 == 0);
        let stack = (layer == i8::from(split)).then_some(scene);
        let floats = stack
            .into_iter()
            .flat_map(|sc| sc.model.stack())
            .flat_map(|id| {
                scene
                    .surfaces
                    .iter()
                    .filter(move |s| s.2 == Some(id) && s.3 == 0)
            });
        let high = scene.surfaces.iter().map(|s| s.3).max().unwrap_or(0);
        let lifted = stack
            .into_iter()
            .flat_map(|_| 1..=high.min(LIFT_MAX))
            .flat_map(|rank| scene.surfaces.iter().filter(move |s| s.3 == rank));
        windows.chain(floats).chain(lifted).map(|s| s.0).collect()
    }

    #[test]
    fn ordered_and_paint_stage_match_reference_order() {
        let config = wm_core::config::Config::parse("", wm_core::keymap::Mods::SUPER).unwrap();
        let mut model = Desktop::new(config.layouts, 1920, 1080);
        for id in [10, 20] {
            model.insert_with_geometry(id, None, None);
            model.float_from_hint(id, Rect::new(0, 0, 100, 100));
        }
        let surfaces = [
            Item(1, 2, None, 0),
            Item(2, 0, None, 2),
            Item(3, 0, Some(20), 0),
            Item(4, -2, None, 0),
            Item(5, 0, Some(10), 0),
            Item(6, 0, Some(10), 1),
            Item(7, 0, None, 0),
            Item(8, 1, None, 0),
            Item(9, 0, None, 9),
            Item(10, 3, None, 0),
        ];
        let scene = Scene {
            surfaces: &surfaces,
            model: &model,
            bounds: Rect::new(0, 0, 1920, 1080),
            background: [0; 4],
        };
        let expected: Vec<_> = (-2..=3)
            .flat_map(|layer| ref_stage(scene, layer, false))
            .collect();
        assert_eq!(scene.ordered().map(|s| s.0).collect::<Vec<_>>(), expected);
        for split in [false, true] {
            for layer in -2..=3 {
                let got: Vec<_> = scene.paint_stage(layer, split).map(|s| s.0).collect();
                assert_eq!(got, ref_stage(scene, layer, split));
            }
        }
    }
}
