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
        for (stack, other, current) in [
            (&self.old, &self.next, false),
            (&self.next, &self.old, true),
        ] {
            for (i, s) in stack.iter().enumerate() {
                if other.get(i) == Some(s) {
                    continue;
                }
                let focus_only = other.get(i).is_some_and(|p| {
                    Geometry {
                        active: s.active,
                        ..*p
                    } == *s
                });
                let mut changed = |area: Rect| {
                    if !focus_only {
                        invalidate(s.id, area, dirty);
                    }
                    for above in &stack[i + 1..] {
                        if above.effects.blur == 0 {
                            continue;
                        }
                        let pad = Grid::new(above.effects.blur, 4).halo();
                        let expanded = Rect::new(
                            area.x.saturating_sub(pad),
                            area.y.saturating_sub(pad),
                            area.w.saturating_add(2 * pad),
                            area.h.saturating_add(2 * pad),
                        );
                        dirty.add(expanded.clip(above.tile));
                    }
                };
                if focus_only {
                    if current {
                        for edge in crate::render::edges(s.tile) {
                            changed(edge);
                        }
                    }
                } else {
                    changed(s.tile);
                }
            }
        }
        std::mem::swap(&mut self.old, &mut self.next);
    }
}
