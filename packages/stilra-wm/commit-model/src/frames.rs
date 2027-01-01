//! A surface's frame callbacks, presentation feedback and tracing state. No `State`.

use wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::WpPresentationFeedback;
use wayland_server::protocol::wl_callback::WlCallback;
use wm_core_api::layout::Rect;
use wm_surface_model::map_log::SurfaceLog;

/// Frame callbacks from the commit that asked to the frame that showed it. The counts are
/// prefixes of `callbacks`.
pub struct SurfaceFrames {
    /// The output whose frame took the surface last; `None` when one frame is for all.
    pub monitor: Option<u32>,
    pub callbacks: Vec<WlCallback>,
    pub committed: usize,
    pub submitted: usize,
    pub vblank: usize,
    pub completed: usize,
    pub presentation: Feedback,
    pub timing: crate::timing::SurfaceTiming,
}

impl Default for SurfaceFrames {
    fn default() -> Self {
        Self {
            monitor: None,
            callbacks: Vec::with_capacity(4),
            committed: 0,
            submitted: 0,
            vblank: 0,
            completed: 0,
            presentation: Default::default(),
            timing: Default::default(),
        }
    }
}

/// What traces and profiles remember between two commits.
#[derive(Default)]
pub struct SurfaceTrace {
    pub log: SurfaceLog,
    pub received_ns: u64,
    /// Last `lazy::gate` mask traced for this surface.
    pub lazy_gate: u32,
    /// Surface-coordinate damage pixels and the buffer rect `viewport_damage` mapped them to,
    /// for the next `surface-buffer-viewport` instant.
    pub viewport_damage: Option<(u64, Rect)>,
    /// Whether the WM-16 `surface-oversized` marker was traced for this image size.
    pub oversized: std::cell::Cell<(i32, i32)>,
    pub mapped: bool,
}

/// Presentation feedback objects at each stage from commit to scanout.
#[derive(Default)]
pub struct Feedback {
    pub pending: Vec<WpPresentationFeedback>,
    pub cached: Vec<WpPresentationFeedback>,
    pub ready: Vec<WpPresentationFeedback>,
    pub submitted: Vec<WpPresentationFeedback>,
    pub submitted_zero_copy: bool,
}

impl Feedback {
    /// No feedback a commit would move or discard: only `submitted` may be waiting.
    #[inline]
    #[must_use]
    pub fn idle(&self) -> bool {
        self.pending.is_empty() && self.cached.is_empty() && self.ready.is_empty()
    }
}
