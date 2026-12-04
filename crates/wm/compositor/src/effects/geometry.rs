use super::{Scene, blur::Grid};
use crate::{render::Damage, state::Surface};
use wm_core::{config::Effects, layout::Rect};

#[derive(PartialEq, Eq, Clone, Copy)]
struct Geometry {
    id: u32,
    tile: Rect,
    buffer: Rect,
    border: bool,
    active: bool,
    opaque: bool,
    effects: Effects,
}

impl Geometry {
    fn new(s: &Surface) -> Option<Self> {
        Some(Self {
            id: s.id,
            tile: s.rect?,
            buffer: s.buffer_rect(),
            border: s.border,
            active: s.active && s.border,
            opaque: s.force_opaque,
            effects: s.effects,
        })
    }
}

#[derive(Default)]
pub struct History {
    old: Vec<Geometry>,
    next: Vec<Geometry>,
}

impl History {
    pub fn update(
        &mut self,
        scene: Scene,
        dirty: &mut Damage,
        mut invalidate: impl FnMut(u32, Rect, &mut Damage),
    ) {
        self.next.clear();
        self.next.extend(scene.ordered().filter_map(Geometry::new));
        if self.old == self.next {
            return;
        }
        for (stack, other) in [(&self.old, &self.next), (&self.next, &self.old)] {
            for (i, s) in stack.iter().enumerate() {
                if other.get(i) == Some(s) {
                    continue;
                }
                invalidate(s.id, s.tile, dirty);
                for above in &stack[i + 1..] {
                    if above.effects.blur == 0 {
                        continue;
                    }
                    let pad = Grid::new(above.effects.blur, 4).halo();
                    let expanded = Rect::new(
                        s.tile.x.saturating_sub(pad),
                        s.tile.y.saturating_sub(pad),
                        s.tile.w.saturating_add(2 * pad),
                        s.tile.h.saturating_add(2 * pad),
                    );
                    dirty.add(expanded.clip(above.tile));
                }
            }
        }
        std::mem::swap(&mut self.old, &mut self.next);
    }
}
