//! Wayland presentation for the toolkit's typed pointer targets.

use stilra_ui::interact::{PointerFeedback, PointerHit, ResizeCursor};
use stilra_wlclient::{
    FrameClock, FrameTicket,
    cursor_shapes::wp_cursor_shape_device_v1::Shape,
    wayland_client::{
        Dispatch, QueueHandle,
        protocol::{wl_callback::WlCallback, wl_surface::WlSurface},
    },
};

/// Cursor shown for a hit returned by the UI.
pub fn shape<K>(hit: PointerHit<K>) -> Shape {
    match hit {
        PointerHit::None => Shape::Default,
        PointerHit::Action(_) | PointerHit::Pointer => Shape::Pointer,
        PointerHit::Text => Shape::Text,
        PointerHit::Drag => Shape::Grab,
        PointerHit::Grabbing => Shape::Grabbing,
        PointerHit::Crosshair => Shape::Crosshair,
        PointerHit::Resize(ResizeCursor::Horizontal) => Shape::EwResize,
        PointerHit::Resize(ResizeCursor::Vertical) => Shape::NsResize,
        PointerHit::Resize(ResizeCursor::DownRight) => Shape::NwseResize,
        PointerHit::Resize(ResizeCursor::DownLeft) => Shape::NeswResize,
    }
}

/// Frame pacing for an independently painted pointer surface. Invalidate when
/// `frame_due` is true and call `present` inside the next successful draw.
/// ```text
/// let clock = stilra_app_surfaces::pointer::Motion::new();
/// assert!(!clock.frame_due());
/// ```
pub struct Motion {
    clock: FrameClock,
    enabled: bool,
    pending: bool,
}

impl Motion {
    pub fn new() -> Self {
        Self {
            clock: FrameClock::new(),
            enabled: crate::motion::MotionPreference::session().enabled(),
            pending: false,
        }
    }

    pub fn frame_due(&self) -> bool {
        self.pending && self.clock.ready()
    }

    pub fn sample(&self, now: u64) -> u64 {
        if self.enabled { now } else { u64::MAX }
    }

    /// Keeps frames coming while `moving` (a scroll glide) on top of pointer fades. Call after
    /// `present` in the same draw.
    pub fn keep<D>(&mut self, moving: bool, surface: &WlSurface, queue: &QueueHandle<D>)
    where
        D: Dispatch<WlCallback, FrameTicket> + 'static,
    {
        if self.enabled && moving {
            self.pending = true;
            self.clock.request(surface, queue);
        }
    }

    pub fn present<K: Copy + Eq, D>(
        &mut self,
        feedback: &PointerFeedback<K>,
        now: u64,
        surface: &WlSurface,
        queue: &QueueHandle<D>,
    ) where
        D: Dispatch<WlCallback, FrameTicket> + 'static,
    {
        self.pending = self.enabled && feedback.moving(now, |_| true);

        if self.pending {
            self.clock.request(surface, queue);
        }
    }
}

impl Default for Motion {
    fn default() -> Self {
        Self::new()
    }
}
