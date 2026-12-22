use crate::state::State;
use crate::trace::Event;
use wm_core::{floating::keep_corner, layout::Rect};

impl State {
    pub fn update_stack_roots(&mut self) {
        let mut floating = std::mem::take(&mut self.arrange_scratch.floating);
        floating.clear();
        floating.extend(self.model.stack());
        if floating.is_empty() {
            for s in &mut self.surfaces {
                s.stack_root = None;
            }
        } else if self.surfaces.iter().any(crate::state::Surface::is_child) {
            let mut index = std::mem::take(&mut self.arrange_scratch.parents);
            index.rebuild(&self.surfaces);
            for i in 0..self.surfaces.len() {
                let root = self.surfaces[index.root(&self.surfaces, i)].id;
                self.surfaces[i].stack_root = floating.contains(&root).then_some(root);
            }
            self.arrange_scratch.parents = index;
        } else {
            for s in &mut self.surfaces {
                s.stack_root = floating.contains(&s.id).then_some(s.id);
            }
        }
        self.arrange_scratch.floating = floating;
        // Stacking changed: a peek whose window left the screen or rose ends.
        self.peek_validate();
    }

    pub fn set_floating(&mut self, id: u32, on: bool, center: Option<(i32, i32)>) {
        self.set_floating_at(id, on, center, None);
    }

    pub(super) fn set_floating_at(
        &mut self,
        id: u32,
        on: bool,
        center: Option<(i32, i32)>,
        move_origin: Option<Rect>,
    ) {
        let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id) else {
            return;
        };

        let area = self.model.window_monitor(id).map_or_else(
            || self.model.usable_area(),
            |on| self.model.monitor_area(on),
        );
        let (cx, cy) = center
            .or_else(|| {
                s.parent_id
                    .and_then(|id| self.model.rect(id))
                    .map(|r| (r.x + r.w / 2, r.y + r.h / 2))
            })
            .unwrap_or((area.x + area.w / 2, area.y + area.h / 2));
        let mut r = s.limits.centered(
            (cx, cy),
            (s.geometry_rect().w, s.geometry_rect().h),
            s.border_width(),
        );
        if center.is_none() {
            r = keep_corner(r, area, area);
        }
        let first = on && !s.ever_floated && s.top.is_some();

        if self.model.set_float(id, on, r) {
            s.prefer_size = first && move_origin.is_none();
            s.configured = None;
            s.anchor_buffer = (false, false);
            s.ever_floated |= on;
            s.resize_serial = None;

            if let Some(rect) = move_origin.or_else(|| self.model.rect(id)) {
                self.model.place(id, rect);
            }

            self.trace.push(Event::Float(id, on));
            self.arrange();
        }
    }
}
