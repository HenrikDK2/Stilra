//! What each monitor keeps for itself while several show the desktop.
//!
//! `State` holds the damage, planes, colour stage and images of one monitor. While several
//! are connected each has a [`View`] here; drawing one, or completing its flip, exchanges
//! its view with what `State` holds ([`State::in_view`]). The parts of one of them, its home,
//! stay in `State` in between. A single monitor has no view, and nothing is exchanged.
use super::{
    Damage, direct::DirectScanout, output_color::OutputColor, sdr_hardware::SdrHardware,
    sdr_output::SdrOutput,
};
use crate::state::State;
use std::io;
use stilra_color::ColorDescription;
use wm_core::layout::Rect;

mod frame;
use crate::render::gpu::propagation::PropagationStateOps as _;
#[cfg(feature = "unit-tests")]
pub(crate) use frame::monitor_composed;
#[cfg(feature = "unit-tests")]
mod tests;

#[derive(Default)]
pub(crate) struct Views {
    /// Empty while one monitor shows the whole desktop.
    list: Vec<View>,
    /// Index of the monitor whose turn it is.
    entered: Option<usize>,
}

struct View {
    /// Id of the output it shows.
    output: u32,
    area: Rect,
    /// What the monitor still has to draw; while it is drawn, the damage of the desktop.
    dirty: Damage,
    /// `None` for the one at home; another one holds the home parts during its turn.
    parts: Option<Box<Parts>>,
}

#[derive(Default)]
struct Parts {
    direct: DirectScanout,
    presentation_seq: u64,
    color: Color,
    /// Made when the monitor is drawn next.
    gpu: Option<crate::gpu::View>,
}

/// How a monitor's colours leave the renderer.
#[derive(Default)]
struct Color {
    sdr_output: Option<Box<SdrOutput>>,
    sdr_source: Option<(
        wm_core::config::ColorTuning,
        Option<stilra_color::IccProfile>,
    )>,
    sdr_hardware: SdrHardware,
    output_color: Option<Box<OutputColor>>,
    control: super::color_control::MonitorColor,
}

impl Parts {
    /// Those of another monitor, with the policy of `direct`.
    fn beside(direct: &DirectScanout) -> Self {
        let mut parts = Self::default();
        parts.direct.allow_tearing = direct.allow_tearing;
        parts
    }

    /// The monitor shows `area` from now on. The images of `State` follow when drawn.
    fn show(&mut self, area: Rect, resized: bool) {
        if resized {
            self.lose_images();
        } else if let Some(gpu) = &mut self.gpu {
            gpu.move_to(area);
        }
    }

    fn lose_images(&mut self) {
        self.gpu = None;

        if let Some(scanout) = &mut self.direct.scanout {
            scanout.gpu.lose_targets();
        }
    }
}

impl Views {
    fn index(&self, output: u32) -> Option<usize> {
        self.list.iter().position(|view| view.output == output)
    }

    /// Whether the parts of `output`'s monitor are kept here now, not in `State`.
    pub(crate) fn keeps(&self, output: u32) -> bool {
        let held = |view: &View| view.output == output && view.parts.is_some();

        // perf-ok: small fixed list (one per monitor).
        self.list.iter().any(held) && self.entered != self.index(output)
    }

    /// Whether the frame at hand is for `output`; one frame is for all without views.
    pub(crate) fn draws(&self, output: u32) -> bool {
        self.entered
            .is_none_or(|index| self.list[index].output == output)
    }

    /// Whether the brightness of a monitor that is not at hand moves.
    pub(crate) fn easing(&self) -> bool {
        let parts = self.list.iter().filter_map(|view| view.parts.as_deref());

        parts
            .map(|parts| &parts.color.control.eased)
            .any(super::white_ease::WhiteEase::active)
    }

    /// The colours the monitor of `output` shows; `None` while one frame is for all. Outside
    /// every monitor the first one counts.
    pub(crate) fn color_of(
        &self,
        output: Option<u32>,
        render: &super::Renderer,
    ) -> Option<ColorDescription> {
        let index = output.and_then(|output| self.index(output)).unwrap_or(0);

        self.several().then(|| {
            self.output_color(index, render)
                .map_or_else(Default::default, |color| color.description)
        })
    }

    /// The HDR stage of a monitor, in `State` or here.
    fn output_color<'a>(
        &'a self,
        index: usize,
        render: &'a super::Renderer,
    ) -> Option<&'a OutputColor> {
        self.held_parts(index)
            .map_or(&render.output_color, |parts| &parts.color.output_color)
            .as_deref()
    }

    fn held_parts(&self, index: usize) -> Option<&Parts> {
        let parts = |index: usize| self.list.get(index).and_then(|view| view.parts.as_deref());
        // The monitor whose turn it is left the home parts in its place.
        match (self.entered, parts(index)) {
            (Some(entered), _) if entered == index => None,
            (Some(entered), None) => parts(entered),
            (_, held) => held,
        }
    }

    pub(super) fn monitor_color<'a>(
        &'a self,
        output: u32,
        render: &'a super::Renderer,
    ) -> (&'a super::color_control::MonitorColor, bool) {
        match self.index(output).and_then(|index| self.held_parts(index)) {
            Some(parts) => (&parts.color.control, parts.color.output_color.is_some()),
            None => (&render.color_control.monitor, render.output_color.is_some()),
        }
    }

    /// Whether any monitor shows HDR.
    pub(crate) fn any_hdr(&self, render: &super::Renderer) -> bool {
        let others = self.list.iter().filter_map(|view| view.parts.as_deref());

        render.output_color.is_some() || { others }.any(|parts| parts.color.output_color.is_some())
    }

    /// The outputs drawn one at a time.
    pub(crate) fn outputs(&self) -> Vec<u32> {
        self.list.iter().map(|view| view.output).collect()
    }

    /// Whether several monitors are drawn one at a time.
    pub(crate) fn several(&self) -> bool {
        !self.list.is_empty()
    }
}

impl State {
    /// Draws `outputs` separately from now on. The first one keeps what `State` holds.
    pub(crate) fn split_views(&mut self, outputs: &[u32]) {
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

    /// Forgets the monitor of `output`, whose planes are off. The last one that is left
    /// shows the whole desktop again.
    pub(crate) fn drop_view(&mut self, output: u32) {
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

    /// The only monitor draws the whole desktop again.
    pub(crate) fn join_views(&mut self) {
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

    /// Follows a change of the output layout: every monitor repaints its area.
    pub(crate) fn place_views(&mut self) {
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

    /// Hands the damage of the desktop to the monitors that show it.
    pub(crate) fn deal_damage(&mut self) {
        debug_assert!(self.views.entered.is_none());

        if self.dirty.is_empty() {
            return;
        }

        self.spread_damage();

        for view in &mut self.views.list {
            view.dirty.add_all(&self.dirty, view.area);
        }

        self.dirty.clear();
    }

    /// Runs `act` with the parts of the monitor of `output`. Without views, or when that
    /// monitor's turn it is already, that changes nothing.
    pub(crate) fn in_view<T>(&mut self, output: u32, act: impl FnOnce(&mut Self) -> T) -> T {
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

    /// Runs `act` once with the parts of each monitor, or once without views.
    pub(crate) fn every_view(&mut self, act: impl Fn(&mut Self)) {
        if !self.views.several() {
            return act(self);
        }

        for output in self.views.outputs() {
            self.in_view(output, &act);
        }
    }

    /// Like [`Self::in_view`], for a frame: the monitor gets images first when it has none.
    pub(crate) fn draw_view<T>(
        &mut self,
        output: u32,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> io::Result<T> {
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

    /// The renderer is made for one monitor; another gets its images with its first frame.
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

    /// The renderer is gone, and the images of every monitor with it.
    pub(crate) fn forget_view_images(&mut self) {
        for view in &mut self.views.list {
            view.dirty.add(view.area);

            if let Some(parts) = &mut view.parts {
                parts.lose_images();
            }
        }
    }
}
