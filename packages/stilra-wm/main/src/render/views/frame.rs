//! What a frame is for: one monitor's part of the desktop, or all of it.
use crate::{
    prelude::*,
    render::Damage,
    state::{Output, State, Surface},
};
use wm_core::layout::Rect;

/// The surfaces whose callbacks and feedback follow the frames of one monitor: those it
/// shows most of. Without views every frame is for all of them.
#[derive(Clone, Copy, Default)]
pub(crate) struct Scope {
    output: Option<u32>,
    primary: u32,
    /// The output under the pointer.
    pointer: u32,
}

impl Scope {
    /// Whether the frame at hand shows `surface`. `pointer`: it is the pointer image.
    pub(crate) fn shows(self, surface: &Surface, pointer: bool) -> bool {
        let shown = if pointer {
            self.pointer
        } else {
            surface.output.unwrap_or(self.primary)
        };

        self.output.is_none_or(|output| output == shown)
    }

    /// Like [`Self::shows`], and the frame reports to the surface once it is on screen.
    pub(crate) fn take(self, surface: &mut Surface, pointer: bool) -> bool {
        if !self.shows(surface, pointer) {
            return false;
        }

        if surface.frames.monitor != self.output {
            surface.frames.monitor = self.output;
            surface.recall_feedback();
        }

        true
    }

    /// Whether the frame at hand was the last one to take `surface`.
    pub(crate) fn took(self, surface: &Surface) -> bool {
        self.output.is_none() || surface.frames.monitor == self.output
    }
}

impl super::Views {
    /// Whether `State.render.gpu` belongs to the entered monitor.
    ///
    /// A secondary monitor whose images are not allocated yet (`parts.gpu == None`)
    /// skips `gpu.swap_view` in `exchange_parts`, leaving `State.render.gpu` aliasing
    /// the home monitor.
    pub(crate) fn entered_has_gpu(&self) -> bool {
        self.entered.is_none_or(|index| {
            self.list[index]
                .parts
                .as_ref()
                .is_none_or(|parts| parts.gpu.is_some())
        })
    }

    /// Whether any monitor has a fresh GPU capture for `epoch`, inspecting stored views
    /// in place without allocating or swapping.
    pub(crate) fn any_fresh_gpu_capture(&self, gpu: &crate::gpu::Renderer, epoch: u64) -> bool {
        gpu.capture_fresh(epoch)
            || self
                .list
                .iter()
                .filter_map(|view| view.parts.as_deref())
                .filter_map(|parts| parts.gpu.as_ref())
                .any(|view| view.capture_fresh(epoch))
    }
}

/// Views frame behaviour of the compositor.
pub(crate) trait ViewsFrameState: Sized {
    /// The part of the desktop this frame draws: everything with one monitor.
    fn drawn_area(&self) -> Rect;
    /// `rect` of the desktop in pixels of the monitor this frame is for.
    fn on_monitor(&self, rect: Rect) -> Rect;
    /// `rect` of the monitor this frame is for in pixels of the desktop.
    fn on_desktop(&self, rect: Rect) -> Rect;
    /// The output this frame is for: the primary one unless several monitors are drawn.
    fn drawn_output(&self) -> &Output;
    /// Whether anything of `surface` can be on the monitor this frame is for.
    fn reaches_drawn(&self, surface: &Surface) -> bool;
    /// Runs `act` with the parts of the monitor that shows surface `index`.
    fn in_view_of<T>(&mut self, index: usize, act: impl FnOnce(&mut Self) -> T) -> T;
    /// The fullscreen window of the monitor this frame is for; with one monitor it counts
    /// while it has the focus.
    fn drawn_fullscreen(&self) -> Option<u32>;
    /// The fullscreen windows on the monitor this frame is for.
    fn fullscreen_windows(&self) -> impl Iterator<Item = &Surface>;
    /// Which surfaces the frame at hand is for.
    fn frame_scope(&self) -> Scope;
    /// The areas of monitors whose latest frame is not in `State.frame` as the scene is
    /// now: a client buffer is scanned out, or damage waits without a fresh GPU capture
    /// for the current capture epoch.
    fn stale_areas(&mut self) -> Vec<Rect>;
}

impl ViewsFrameState for State {
    fn drawn_area(&self) -> Rect {
        self.views
            .entered
            .map_or_else(|| self.bounds(), |index| self.views.list[index].area)
    }

    fn on_monitor(&self, rect: Rect) -> Rect {
        let area = self.drawn_area();

        Rect::new(rect.x - area.x, rect.y - area.y, rect.w, rect.h)
    }

    fn on_desktop(&self, rect: Rect) -> Rect {
        let area = self.drawn_area();

        Rect::new(rect.x + area.x, rect.y + area.y, rect.w, rect.h)
    }

    fn drawn_output(&self) -> &Output {
        self.views
            .entered
            .map(|index| self.views.list[index].output)
            .and_then(|id| self.outputs.iter().find(|output| output.id == id))
            .unwrap_or(&self.outputs[0])
    }

    fn reaches_drawn(&self, surface: &Surface) -> bool {
        let Some(index) = self.views.entered else {
            return true;
        };

        let area = self.views.list[index].area;
        let mut painted = Damage::new(self.w, self.h);
        let drawn = surface.visual.as_ref().map(|visual| visual.tile);

        for tile in surface.rect.into_iter().chain(drawn) {
            painted.window(surface, tile, tile);
        }

        painted.iter().any(|rect| !rect.clip(area).is_empty())
    }

    fn in_view_of<T>(&mut self, index: usize, act: impl FnOnce(&mut Self) -> T) -> T {
        match self.surfaces[index].output {
            Some(output) => self.in_view(output, act),
            None => act(self),
        }
    }

    fn drawn_fullscreen(&self) -> Option<u32> {
        if !self.views.several() {
            let current = self.model.current();
            return current.filter(|id| self.model.fullscreen(*id));
        }

        self.fullscreen_windows().next().map(|surface| surface.id)
    }

    fn fullscreen_windows(&self) -> impl Iterator<Item = &Surface> {
        let fullscreen = self.model.has_fullscreen();

        self.surfaces.iter().filter(move |surface| {
            fullscreen
                && surface.rect.is_some()
                && self.model.fullscreen(surface.id)
                && self.reaches_drawn(surface)
        })
    }

    fn frame_scope(&self) -> Scope {
        let Some(index) = self.views.entered else {
            return Scope::default();
        };

        Scope {
            output: Some(self.views.list[index].output),
            primary: self.outputs[0].id,
            pointer: self.outputs[self.output_at(self.pointer.hover.position)].id,
        }
    }

    fn stale_areas(&mut self) -> Vec<Rect> {
        let root_dirty = !self.dirty.is_empty();
        let stale = |state: &mut Self| {
            let dirty = root_dirty || !state.dirty.is_empty();
            let composed = monitor_composed(
                state.direct.presented.is_some(),
                dirty,
                state.gpu_capture_ready(),
                state.gpu_capture_fresh(),
            );

            (!composed).then(|| state.drawn_area())
        };

        if !self.views.several() {
            return stale(self).into_iter().collect();
        }

        let outputs = self.views.outputs().into_iter();
        outputs
            .filter_map(|output| self.in_view(output, stale))
            .collect()
    }
}

/// Whether a monitor's composed output in `State.frame` can be delivered now.
///
/// Pending next-frame damage does not stall delivery once a GPU capture for the
/// current capture epoch has already completed cleanly.
pub(crate) fn monitor_composed(
    direct: bool,
    dirty: bool,
    gpu_ready: bool,
    gpu_fresh: bool,
) -> bool {
    !direct && gpu_ready && (!dirty || gpu_fresh)
}
