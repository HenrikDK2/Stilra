use crate::output::outputs::output_at;
use crate::state::State;
use crate::trace::Event;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::surface_scale::SurfaceScaleSurface as _;
use wm_core::floating::keep_corner;
use wm_core::layout::Rect;

/// Drag float behaviour of the compositor.
pub trait DragFloatState {
    fn update_stack_roots(&mut self);
    fn set_floating(&mut self, id: u32, on: bool, center: Option<(i32, i32)>);
    fn set_floating_at(
        &mut self,
        id: u32,
        on: bool,
        center: Option<(i32, i32)>,
        move_origin: Option<Rect>,
    );
}

impl DragFloatState for State {
    fn update_stack_roots(&mut self) {
        let mut floating = std::mem::take(&mut self.scratch.arrange.floating);
        floating.clear();
        floating.extend(self.model.stack());
        if floating.is_empty() {
            for s in &mut self.surfaces {
                s.order.root = None;
            }
        } else if self.surfaces.iter().any(crate::state::Surface::is_child) {
            let mut index = std::mem::take(&mut self.scratch.arrange.parents);
            index.rebuild(&self.surfaces);
            for i in 0..self.surfaces.len() {
                let root = self.surfaces[index.root(&self.surfaces, i)].id;
                self.surfaces[i].order.root = floating.contains(&root).then_some(root);
            }
            self.scratch.arrange.parents = index;
        } else {
            for s in &mut self.surfaces {
                s.order.root = floating.contains(&s.id).then_some(s.id);
            }
        }
        self.scratch.arrange.floating = floating;
    }

    #[inline]
    fn set_floating(&mut self, id: u32, on: bool, center: Option<(i32, i32)>) {
        self.set_floating_at(id, on, center, None);
    }

    fn set_floating_at(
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
                s.window
                    .parent_id
                    .and_then(|id| self.model.rect(id))
                    .map(|r| (r.x + r.w / 2, r.y + r.h / 2))
            })
            .unwrap_or((area.x + area.w / 2, area.y + area.h / 2));
        let mut r = s.window.limits.centered(
            (cx, cy),
            (s.geometry_rect().w, s.geometry_rect().h),
            s.border_width(),
        );
        if center.is_none() {
            r = keep_corner(r, area, area);
        }
        let first = on && !s.window.ever_floated && s.window.toplevel.is_some();

        if self.model.set_float(id, on, r) {
            s.window.prefer_size = first && move_origin.is_none();
            s.configures.sent = None;
            s.window.anchor_buffer = (false, false);
            s.window.ever_floated |= on;
            s.window.resize_serial = None;

            if let Some(rect) = move_origin.or_else(|| self.model.rect(id)) {
                self.model.place(id, rect);
            }

            self.trace.push(Event::Float(id, on));
            self.arrange();
        }
    }
}

/// A floating window dropped with its center on another output joins
/// the workspace shown there.
pub(crate) fn drop_on_output(state: &mut State, id: u32) {
    if state.outputs.len() < 2 {
        return;
    }

    let Some(rect) = state.model.rect(id) else {
        return;
    };

    let center = (
        f64::from(rect.x + rect.w / 2),
        f64::from(rect.y + rect.h / 2),
    );
    let target = output_at(state, center);

    if state.model.window_monitor(id) == Some(target) || !state.model.floating(id) {
        return;
    }

    state.model.adopt(id, target);
    let text = format!("output-move {id} {}", state.outputs[target].name);
    state.trace.push(crate::trace::Event::Text(text.into()));
    state.arrange();
}
