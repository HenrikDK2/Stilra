//! Frame callbacks, presentation feedback and per-surface tracing.

use wayland_server::protocol::wl_callback::WlCallback;
use wm_core::layout::Rect;

/// Frame callbacks from the commit that asked to the frame that showed it. The counts are
/// prefixes of `callbacks`.
pub(crate) struct SurfaceFrames {
    /// The output whose frame took the surface last; `None` when one frame is for all.
    pub(crate) monitor: Option<u32>,
    pub(crate) callbacks: Vec<WlCallback>,
    pub(crate) committed: usize,
    pub(crate) submitted: usize,
    pub(crate) vblank: usize,
    pub(crate) completed: usize,
    pub(crate) presentation: crate::handlers::presentation::Feedback,
    pub(crate) timing: crate::handlers::commit_timing::SurfaceTiming,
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
pub(crate) struct SurfaceTrace {
    pub(crate) log: crate::diagnostics::SurfaceLog,
    pub(crate) received_ns: u64,
    /// Last `lazy::gate` mask traced for this surface.
    pub(crate) lazy_gate: u32,
    /// Surface-coordinate damage pixels and the buffer rect `viewport_damage` mapped them to,
    /// for the next `surface-buffer-viewport` instant.
    pub(crate) viewport_damage: Option<(u64, Rect)>,
    /// Whether the WM-16 `surface-oversized` marker was traced for this image size.
    pub(crate) oversized: std::cell::Cell<(i32, i32)>,
    pub(crate) mapped: bool,
}
