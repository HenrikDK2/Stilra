//! The output list: where each output sits in the canvas (the compositor
//! frame, physical pixels) and in the global logical space clients see.
//! Design: `docs/design/multi-output.md`.

use crate::scale::Scale;
use wayland_server::backend::GlobalId;
use wm_core::layout::Rect;

/// One output (monitor, headless head or nested host window).
pub struct Output {
    /// Stable id; the data of this output's `wl_output` global and objects.
    pub id: u32,
    /// Connector-style name sent as `wl_output.name` and `xdg_output.name`.
    pub name: String,
    /// Physical rectangle inside the canvas.
    pub canvas: Rect,
    /// Top-left corner in the global logical space.
    pub position: (i32, i32),
    pub scale: Scale,
    pub refresh_mhz: i32,
    /// The `wl_output` global, once registered.
    pub global: Option<GlobalId>,
}

impl Output {
    /// Output `id` of `w` x `h` physical pixels at the canvas origin, named `WM-<id>`.
    pub fn new(id: u32, w: i32, h: i32) -> Self {
        Self {
            id,
            name: format!("WM-{id}"),
            canvas: Rect::new(0, 0, w, h),
            position: (0, 0),
            scale: Scale::ONE,
            refresh_mhz: 60_000,
            global: None,
        }
    }

    /// Size in logical units.
    pub fn logical_size(&self) -> (i32, i32) {
        self.scale.size_to_logical((self.canvas.w, self.canvas.h))
    }
}
