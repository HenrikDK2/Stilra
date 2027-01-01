//! What each monitor keeps for itself while several show the desktop.
//!
//! `State` holds the damage, planes, colour stage and images of one monitor. While several
//! are connected each has a [`View`] here; drawing one, or completing its flip, exchanges
//! its view with what `State` holds. The parts of one of them, its home, stay in `State` in
//! between. A single monitor has no view, and nothing is exchanged.
use crate::direct::DirectScanout;
use stilra_color::{ColorDescription, IccProfile};
use stilra_sys_vulkan_canvas as vk;
use wm_core_api::{damage::Damage, layout::Rect};
use wm_settings::config::ColorTuning;
use wm_view_model::{
    color_control::MonitorColor,
    output_color::OutputColor,
    sdr_stage::{SdrHardware, SdrOutput},
    white_ease::WhiteEase,
};

#[derive(Default)]
pub struct Views {
    /// Empty while one monitor shows the whole desktop.
    pub list: Vec<View>,
    /// Index of the monitor whose turn it is.
    pub entered: Option<usize>,
}

pub struct View {
    /// Id of the output it shows.
    pub output: u32,
    pub area: Rect,
    /// What the monitor still has to draw; while it is drawn, the damage of the desktop.
    pub dirty: Damage,
    /// `None` for the one at home; another one holds the home parts during its turn.
    pub parts: Option<Box<Parts>>,
}

#[derive(Default)]
pub struct Parts {
    pub direct: DirectScanout,
    pub presentation_seq: u64,
    pub color: Color,
    /// Made when the monitor is drawn next.
    pub gpu: Option<Images>,
}

/// How a monitor's colours leave the renderer.
#[derive(Default)]
pub struct Color {
    pub sdr_output: Option<Box<SdrOutput>>,
    pub sdr_source: Option<(ColorTuning, Option<IccProfile>)>,
    pub sdr_hardware: SdrHardware,
    pub output_color: Option<Box<OutputColor>>,
    pub control: MonitorColor,
}

impl Parts {
    /// Those of another monitor, with the policy of `direct`.
    pub fn beside(direct: &DirectScanout) -> Self {
        let mut parts = Self::default();
        parts.direct.allow_tearing = direct.allow_tearing;
        parts
    }

    /// The monitor shows `area` from now on. The images of `State` follow when drawn.
    pub fn show(&mut self, area: Rect, resized: bool) {
        if resized {
            self.lose_images();
        } else if let Some(gpu) = &mut self.gpu {
            gpu.move_to(area);
        }
    }

    pub fn lose_images(&mut self) {
        self.gpu = None;

        if let Some(scanout) = &mut self.direct.scanout {
            scanout.gpu.lose_targets();
        }
    }
}

impl Views {
    /// The colours the monitor of `output` shows; `None` while one frame is for all. Outside
    /// every monitor the first one counts. `home` is the HDR stage `State` holds.
    pub fn color_of(
        &self,
        output: Option<u32>,
        home: Option<&OutputColor>,
    ) -> Option<ColorDescription> {
        let index = output.and_then(|output| self.index(output)).unwrap_or(0);

        self.several().then(|| {
            self.output_color(index, home)
                .map_or_else(Default::default, |color| color.description)
        })
    }

    /// The HDR stage of a monitor, in `State` or here.
    fn output_color<'a>(
        &'a self,
        index: usize,
        home: Option<&'a OutputColor>,
    ) -> Option<&'a OutputColor> {
        self.held_parts(index)
            .map_or(home, |parts| parts.color.output_color.as_deref())
    }

    /// The color control of the monitor of `output` and whether it shows HDR.
    pub fn monitor_color<'a>(
        &'a self,
        output: u32,
        home: &'a MonitorColor,
        home_hdr: bool,
    ) -> (&'a MonitorColor, bool) {
        match self.index(output).and_then(|index| self.held_parts(index)) {
            Some(parts) => (&parts.color.control, parts.color.output_color.is_some()),
            None => (home, home_hdr),
        }
    }

    /// Whether any monitor shows HDR.
    pub fn any_hdr(&self, home_hdr: bool) -> bool {
        let others = self.list.iter().filter_map(|view| view.parts.as_deref());

        home_hdr || { others }.any(|parts| parts.color.output_color.is_some())
    }

    pub fn index(&self, output: u32) -> Option<usize> {
        self.list.iter().position(|view| view.output == output)
    }

    /// Whether the parts of `output`'s monitor are kept here now, not in `State`.
    pub fn keeps(&self, output: u32) -> bool {
        let held = |view: &View| view.output == output && view.parts.is_some();

        // perf-ok: small fixed list (one per monitor).
        self.list.iter().any(held) && self.entered != self.index(output)
    }

    /// Whether the frame at hand is for `output`; one frame is for all without views.
    pub fn draws(&self, output: u32) -> bool {
        self.entered
            .is_none_or(|index| self.list[index].output == output)
    }

    /// Whether the brightness of a monitor that is not at hand moves.
    pub fn easing(&self) -> bool {
        let parts = self.list.iter().filter_map(|view| view.parts.as_deref());

        parts
            .map(|parts| &parts.color.control.eased)
            .any(WhiteEase::active)
    }

    pub fn held_parts(&self, index: usize) -> Option<&Parts> {
        let parts = |index: usize| self.list.get(index).and_then(|view| view.parts.as_deref());
        // The monitor whose turn it is left the home parts in its place.
        match (self.entered, parts(index)) {
            (Some(entered), _) if entered == index => None,
            (Some(entered), None) => parts(entered),
            (_, held) => held,
        }
    }

    /// The outputs drawn one at a time.
    pub fn outputs(&self) -> Vec<u32> {
        self.list.iter().map(|view| view.output).collect()
    }

    /// Whether several monitors are drawn one at a time.
    pub fn several(&self) -> bool {
        !self.list.is_empty()
    }

    /// Whether `State.render.gpu` belongs to the entered monitor.
    ///
    /// A secondary monitor whose images are not allocated yet (`parts.gpu == None`)
    /// skips `gpu.swap_view` in `exchange_parts`, leaving `State.render.gpu` aliasing
    /// the home monitor.
    pub fn entered_has_gpu(&self) -> bool {
        self.entered.is_none_or(|index| {
            self.list[index]
                .parts
                .as_ref()
                .is_none_or(|parts| parts.gpu.is_some())
        })
    }

    /// Whether any monitor has a fresh GPU capture for `epoch`, inspecting stored views
    /// in place without allocating or swapping.
    pub fn any_fresh_gpu_capture(&self, fresh: bool, epoch: u64) -> bool {
        fresh
            || self
                .list
                .iter()
                .filter_map(|view| view.parts.as_deref())
                .filter_map(|parts| parts.gpu.as_ref())
                .any(|view| view.capture_fresh(epoch))
    }
}

#[derive(Default)]
pub struct Sprite {
    /// Visible sprite rectangle of the last drawn frame.
    pub drawn: Option<Rect>,
    /// Cursor generation the texture holds.
    pub uploaded: Option<u64>,
}

/// The images and readback of a monitor that is not being drawn.
pub struct Images {
    pub screen: vk::Screen,
    pub direct: bool,
    pub hdr_scene: bool,
    pub capture: wm_gpu::capture::Readback,
    pub mirror: wm_gpu::dumb::Mirroring,
    pub cursor: Sprite,
}

impl Images {
    /// The monitor is elsewhere on the desktop; its images keep their size.
    pub fn move_to(&mut self, area: Rect) {
        self.screen.move_to(area.x, area.y);
    }

    /// Whether this monitor's stored GPU readback completed cleanly for `epoch`.
    pub fn capture_fresh(&self, epoch: u64) -> bool {
        !self.direct && !self.capture.pending() && self.capture.completed_epoch() == Some(epoch)
    }
}
