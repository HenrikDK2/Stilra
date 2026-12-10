use crate::blur::Grid;

use wm_core::{config::Effects, damage::Damage, layout::Rect};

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
    pub fn update(
        &mut self,
        geometry: impl Iterator<Item = Geometry>,
        dirty: &mut Damage,
        mut invalidate: impl FnMut(u32, Rect, &mut Damage),
    ) {
        self.next.clear();
        self.next.extend(geometry);

        if self.old == self.next {
            return;
        }

        for (stack, other) in [(&self.old, &self.next), (&self.next, &self.old)] {
            for (i, s) in stack.iter().enumerate() {
                if other.get(i) == Some(s) {
                    continue;
                }

                let area = s.tile;
                invalidate(s.id, area, dirty);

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
