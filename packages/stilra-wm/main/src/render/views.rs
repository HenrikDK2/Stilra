//! What each monitor keeps for itself while several show the desktop.
//!
//! `State` holds the damage, planes, colour stage and images of one monitor. While several
//! are connected each has a [`View`] here; drawing one, or completing its flip, exchanges
//! its view with what `State` holds ([`State::in_view`]). The parts of one of them, its home,
//! stay in `State` in between. A single monitor has no view, and nothing is exchanged.
use super::Damage;
use crate::render::color_announce::ColorState as _;
use crate::render::gpu::view::GpuViewRenderer;
use crate::state::State;
use crate::state::access::AccessState as _;
use std::io;
#[cfg(feature = "unit-tests")]
use stilra_color::ColorDescription;
use wm_core::layout::Rect;

pub(crate) mod frame;
#[cfg(feature = "unit-tests")]
pub(crate) use frame::monitor_composed;
#[cfg(feature = "unit-tests")]
mod tests;

use wm_scanout_model::views::Parts;
use wm_scanout_model::views::View;
pub(crate) use wm_scanout_model::views::Views;

/// Views behaviour of the compositor.
pub(crate) trait ViewsState: Sized {
    /// Draws `outputs` separately from now on. The first one keeps what `State` holds.
    fn split_views(&mut self, outputs: &[u32]);
    /// Forgets the monitor of `output`, whose planes are off. The last one that is left
    /// shows the whole desktop again.
    fn drop_view(&mut self, output: u32);
    /// The only monitor draws the whole desktop again.
    fn join_views(&mut self);
    /// Follows a change of the output layout: every monitor repaints its area.
    fn place_views(&mut self);
    /// Hands the damage of the desktop to the monitors that show it.
    fn deal_damage(&mut self);
    /// Runs `act` with the parts of the monitor of `output`. Without views, or when that
    /// monitor's turn it is already, that changes nothing.
    fn in_view<T>(&mut self, output: u32, act: impl FnOnce(&mut Self) -> T) -> T;
    /// Runs `act` once with the parts of each monitor, or once without views.
    fn every_view(&mut self, act: impl Fn(&mut Self));
    /// Like [`Self::in_view`], for a frame: the monitor gets images first when it has none.
    fn draw_view<T>(&mut self, output: u32, draw: impl FnOnce(&mut Self) -> T) -> io::Result<T>;
    fn enter_view(&mut self, index: usize);
    fn leave_view(&mut self, index: usize);
    /// The renderer is made for one monitor; another gets its images with its first frame.
    fn give_images(&mut self, index: usize) -> io::Result<()>;
    fn exchange(&mut self, index: usize);
    fn exchange_parts(&mut self, index: usize);
    /// The renderer is gone, and the images of every monitor with it.
    fn forget_view_images(&mut self);
}

impl ViewsState for State {
    fn split_views(&mut self, outputs: &[u32]) {
        for &id in outputs {
            if self.views.index(id).is_none() {
                let home = self.views.list.is_empty();
                self.views.list.push(View {
                    output: id,
                    area: Rect::default(),
                    dirty: Damage::new(0, 0),
                    parts: (!home).then(|| Box::new(Parts::beside(&self.direct))),
                });
            }
        }

        self.place_views();
    }

    fn drop_view(&mut self, output: u32) {
        let Some(gone) = self.views.index(output) else {
            return;
        };

        if self.views.list[gone].parts.is_none()
            && let Some(heir) = (0..self.views.list.len()).find(|&index| index != gone)
        {
            // Another monitor moves in; its place keeps the parts of the one that is gone.
            self.exchange_parts(heir);
            self.views.list[gone].parts = self.views.list[heir].parts.take();
            self.sync.release.merge(self.views.list[heir].output);
        } else {
            self.sync.release.merge(output);
        }

        let view = self.views.list.remove(gone);

        if let (Some(gpu), Some(images)) = (
            &self.render.gpu,
            view.parts.and_then(|mut parts| parts.gpu.take()),
        ) && let Err(error) = gpu.drop_view(images)
        {
            stilra_log::warn!("renderer", "images of an unplugged monitor: {error}");
        }

        self.join_views();
    }

    fn join_views(&mut self) {
        if self.views.list.len() != 1 {
            return;
        }

        self.views.list.clear();
        self.capture.invalidate_frame();
        self.dirty.add(self.bounds());

        let color = self.render.output_color.as_ref();
        let color = color.map_or_else(Default::default, |color| color.description);
        self.set_output_color(color);
        self.announce_output_color();
    }

    fn place_views(&mut self) {
        self.capture.invalidate_frame();
        let size = (self.w, self.h);

        for view in &mut self.views.list {
            // perf-ok: small fixed list (one per monitor).
            let Some(output) = self.outputs.iter().find(|output| output.id == view.output) else {
                continue;
            };

            let area = output.canvas;
            let resized = (view.area.w, view.area.h) != (area.w, area.h);
            view.area = area;
            view.dirty = Damage::of_monitor(view.area, size);
            view.dirty.add(view.area);

            if let Some(parts) = &mut view.parts {
                parts.show(view.area, resized);
            }
        }
    }

    fn deal_damage(&mut self) {
        debug_assert!(self.views.entered.is_none());

        if self.dirty.is_empty() {
            return;
        }

        crate::render::gpu::propagation::PropagationStateOps::spread_damage(self);

        for view in &mut self.views.list {
            view.dirty.add_all(&self.dirty, view.area);
        }

        self.dirty.clear();
    }

    fn in_view<T>(&mut self, output: u32, act: impl FnOnce(&mut Self) -> T) -> T {
        let Some(index) = self.views.index(output) else {
            return act(self);
        };
        let outer = self.views.entered;

        if outer == Some(index) {
            return act(self);
        }

        if let Some(outer) = outer {
            self.leave_view(outer);
        }

        self.enter_view(index);
        let result = act(self);
        self.leave_view(index);

        if let Some(outer) = outer {
            self.enter_view(outer);
        }

        result
    }

    fn every_view(&mut self, act: impl Fn(&mut Self)) {
        if !self.views.several() {
            return act(self);
        }

        for output in self.views.outputs() {
            self.in_view(output, &act);
        }
    }

    fn draw_view<T>(&mut self, output: u32, draw: impl FnOnce(&mut Self) -> T) -> io::Result<T> {
        if let Some(index) = self.views.index(output) {
            self.give_images(index)?;
        }

        Ok(self.in_view(output, draw))
    }

    fn enter_view(&mut self, index: usize) {
        self.exchange(index);
        self.views.entered = Some(index);
    }

    fn leave_view(&mut self, index: usize) {
        self.views.entered = None;
        self.exchange(index);
        self.views.list[index].dirty.take_beside(&mut self.dirty);
    }

    fn give_images(&mut self, index: usize) -> io::Result<()> {
        let view = &mut self.views.list[index];

        if let (Some(parts), Some(gpu)) = (&mut view.parts, &self.render.gpu)
            && parts.gpu.is_none()
        {
            parts.gpu = Some(gpu.new_view(view.area)?);
            view.dirty.add(view.area);
        }

        Ok(())
    }

    fn exchange(&mut self, index: usize) {
        use std::mem::swap;

        let view = &mut self.views.list[index];
        swap(&mut self.dirty, &mut view.dirty);
        self.exchange_parts(index);
    }

    fn exchange_parts(&mut self, index: usize) {
        use std::mem::swap;

        let view = &mut self.views.list[index];
        let Some(parts) = &mut view.parts else {
            return;
        };

        self.sync.release.exchange(view.output);

        let render = &mut self.render;
        swap(&mut self.direct, &mut parts.direct);
        swap(
            &mut self.clock.presentation_seq,
            &mut parts.presentation_seq,
        );
        swap(&mut render.sdr_output, &mut parts.color.sdr_output);
        swap(&mut render.sdr_source, &mut parts.color.sdr_source);
        swap(&mut render.sdr_hardware, &mut parts.color.sdr_hardware);
        swap(&mut render.output_color, &mut parts.color.output_color);
        swap(&mut render.color_control.monitor, &mut parts.color.control);

        if let (Some(gpu), Some(view)) = (&mut render.gpu, &mut parts.gpu) {
            gpu.swap_view(view);
        }
    }

    fn forget_view_images(&mut self) {
        for view in &mut self.views.list {
            view.dirty.add(view.area);

            if let Some(parts) = &mut view.parts {
                parts.lose_images();
            }
        }
    }
}
