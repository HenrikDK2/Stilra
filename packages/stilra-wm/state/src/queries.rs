//! Reads of state and surfaces that modules on both sides of a crate cut share.

use crate::{GpuRenderer, State, Surface};
use wm_buffer::dmabuf::Image;
use wm_buffer::dmabuf::yuv::conversion::Key;
use wm_trace_model::PresentPath;

impl Surface {
    /// The Y'CbCr key of `image` under the applied representation.
    #[inline]
    pub fn current_key(&self, image: &Image) -> Option<Key> {
        let representation = self.hints.representation.as_ref();

        image.key(representation.map(|state| state.current()))
    }

    /// Like `current_key`, under the representation the next commit applies.
    #[inline]
    pub fn next_key(&self, image: &Image) -> Option<Key> {
        let representation = self.hints.representation.as_ref();

        image.key(representation.map(|state| state.next()))
    }
}

impl GpuRenderer {
    /// Whether the active monitor's GPU readback completed cleanly for `epoch`.
    #[inline]
    pub fn capture_fresh(&self, epoch: u64) -> bool {
        !self.core.direct
            && !self.core.capture.pending()
            && self.core.capture.completed_epoch() == Some(epoch)
    }
}

impl State {
    /// Whether this output supports the unified 10-bpc Gamma 2.2 HDR scene pass
    /// (a pure HDR output, not a legacy single-canvas mixed HDR+SDR desktop).
    #[inline]
    pub fn supports_unified_hdr(&self) -> bool {
        self.render.output_color.is_some() && !self.mixed_hdr() && self.render.sdr_output.is_none()
    }

    #[inline]
    pub fn gpu_busy(&self) -> bool {
        self.render
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.core.pending.is_some())
    }

    /// A white ease needs the frame clock.
    #[inline]
    pub fn white_ease_active(&self) -> bool {
        self.render.color_control.monitor.eased.active() || self.views.easing()
    }

    #[inline]
    pub fn present_path(&self) -> PresentPath {
        self.direct.path.unwrap_or(PresentPath::Compose)
    }

    #[inline]
    pub fn gpu_capture_ready(&self) -> bool {
        self.render
            .gpu
            .as_ref()
            .is_none_or(|gpu| gpu.core.direct || !gpu.core.capture.pending())
    }

    #[inline]
    pub fn gpu_capture_fresh(&self) -> bool {
        self.views.entered_has_gpu()
            && self
                .render
                .gpu
                .as_ref()
                .is_some_and(|gpu| gpu.capture_fresh(self.capture.epoch))
    }
}

/// Bit of output `id` in `Surface::entered`.
#[inline]
pub fn output_bit(id: u32) -> u32 {
    1 << (id % 32)
}

/// The toplevel whose tree holds surface `index`; `None` for an orphan.
pub fn root_of(surfaces: &[Surface], index: usize) -> Option<usize> {
    let mut current = index;

    // Bounded walk, so a parent cycle cannot hang the compositor.
    for _ in 0..surfaces.len() {
        let surface = &surfaces[current];

        let parent = match (&surface.sub, &surface.popups.xdg) {
            (Some(sub), _) => &sub.parent,
            (None, Some(popup)) => &popup.parent,
            (None, None) => return Some(current),
        };

        // perf-ok: small bounded `surfaces`; linear scan beats building an index
        current = surfaces.iter().position(|other| other.obj == *parent)?;
    }

    None
}
