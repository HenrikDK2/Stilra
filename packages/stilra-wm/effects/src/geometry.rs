use crate::blur::Grid;

use wm_core_api::{damage::Damage, layout::Rect};
use wm_settings::config::Effects;

/// What a surface contributes to the backdrops above it: its painted
/// placement and the effect settings of what is drawn there. The root
/// builds one per surface in paint order.
#[derive(PartialEq, Eq, Clone, Copy)]
pub struct Geometry {
    pub id: u32,
    pub tile: Rect,
    pub buffer: Rect,
    pub border: bool,
    pub opaque: bool,
    pub animation_opacity: u8,
    pub alpha_modifier: u32,
    /// Only an active limited region changes the surface's painted contribution.
    pub blur_serial: Option<u32>,
    /// Visible inactive outline: stroke width and clockwise inner radii.
    pub outline: [i32; 5],
    pub effects: Effects,
}

/// Which placement a surface's [`Geometry`] samples.
#[derive(Clone, Copy)]
pub enum GeometryMode {
    /// Layout geometry.
    Layout,
    /// Animated placements, as Vulkan paints them.
    Animated,
}

#[derive(Default)]
pub struct History {
    old: Vec<Geometry>,
    next: Vec<Geometry>,
}

impl History {
    /// Compares this frame's geometry (in paint order) with the last one and
    /// damages what moved, plus the blur halo of every blurred surface above it.
    /// The callback flag marks a changed ID/order prefix, which also changes
    /// this source's own backdrop even when its geometry stayed the same.
    pub fn update(
        &mut self,
        geometry: impl Iterator<Item = Geometry>,
        dirty: &mut Damage,
        mut invalidate: impl FnMut(u32, Rect, bool),
    ) {
        self.next.clear();
        self.next.extend(geometry);

        if self.old == self.next {
            return;
        }

        for (stack, other) in [(&self.old, &self.next), (&self.next, &self.old)] {
            let mut reordered = false;
            for (i, s) in stack.iter().enumerate() {
                reordered |= other.get(i).is_none_or(|other| other.id != s.id);
                if !reordered && other.get(i) == Some(s) {
                    continue;
                }

                let area = s.tile;
                invalidate(s.id, area, reordered);

                for above in &stack[i + 1..] {
                    if above.effects.blur == 0 {
                        continue;
                    }

                    let pad = Grid::new(above.effects.blur).halo();
                    let expanded = Rect::new(
                        area.x.saturating_sub(pad),
                        area.y.saturating_sub(pad),
                        area.w.saturating_add(2 * pad),
                        area.h.saturating_add(2 * pad),
                    );
                    dirty.add(expanded.clip(above.tile));
                }
            }
        }

        std::mem::swap(&mut self.old, &mut self.next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(id: u32) -> Geometry {
        Geometry {
            id,
            tile: Rect::new(0, 0, 96, 96),
            buffer: Rect::new(0, 0, 96, 96),
            border: false,
            opaque: false,
            animation_opacity: 100,
            alpha_modifier: u32::MAX,
            blur_serial: None,
            outline: [0; 5],
            effects: Effects::default(),
        }
    }

    fn changes(history: &mut History, scene: &[Geometry]) -> Vec<(u32, bool)> {
        let mut events = Vec::new();
        history.update(
            scene.iter().copied(),
            &mut Damage::new(96, 96),
            |id, _, reordered| events.push((id, reordered)),
        );
        events
    }

    #[test]
    fn properties_do_not_change_the_id_prefix() {
        let mut scene = [geometry(1), geometry(2), geometry(3)];
        let mut history = History::default();
        changes(&mut history, &scene);
        assert!(changes(&mut history, &scene).is_empty());

        scene[0].alpha_modifier = u32::MAX / 2;
        assert_eq!(changes(&mut history, &scene), [(1, false), (1, false)]);
        scene[1].blur_serial = Some(0);
        assert_eq!(changes(&mut history, &scene), [(2, false), (2, false)]);
        scene[1].blur_serial = Some(1);
        assert_eq!(changes(&mut history, &scene), [(2, false), (2, false)]);
        scene[1].blur_serial = None;
        assert_eq!(changes(&mut history, &scene), [(2, false), (2, false)]);
        scene[1].outline = [1, 8, 0, 0, 0];
        assert_eq!(changes(&mut history, &scene), [(2, false), (2, false)]);
        assert!(changes(&mut history, &scene).is_empty());
    }

    #[test]
    fn replacing_an_id_invalidates_equal_surfaces_above_it() {
        let mut history = History::default();
        changes(&mut history, &[geometry(1), geometry(2), geometry(3)]);
        let events = changes(&mut history, &[geometry(4), geometry(2), geometry(3)]);
        assert_eq!(
            events,
            [
                (1, true),
                (2, true),
                (3, true),
                (4, true),
                (2, true),
                (3, true),
            ]
        );
    }

    #[test]
    fn topology_changes_leave_the_unchanged_prefix_alone() {
        for next in [
            vec![geometry(1), geometry(3)],
            vec![geometry(1), geometry(4), geometry(3)],
            vec![geometry(1), geometry(3), geometry(2)],
        ] {
            let mut history = History::default();
            changes(&mut history, &[geometry(1), geometry(2), geometry(3)]);
            let events = changes(&mut history, &next);
            assert!(!events.is_empty());
            assert!(events.iter().all(|&(id, reordered)| id != 1 && reordered));
            assert!(events.contains(&(3, true)));
            assert!(changes(&mut history, &next).is_empty());
        }
    }
}
