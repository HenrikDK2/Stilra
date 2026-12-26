//! Frame pacing through `wl_surface.frame` callbacks.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_callback, wl_surface::WlSurface},
};

/// Callback state shared between a clock and its pending callback.
#[derive(Default)]
struct Shared {
    /// A callback was requested and has not completed.
    pending: AtomicBool,
    /// Bumped by `reset` so callbacks requested before it are ignored.
    generation: AtomicU64,
    /// Compositor timestamp of the last completed callback, in milliseconds.
    time_ms: AtomicU32,
}

/// User data of a frame callback: the clock it belongs to and its generation.
/// Named only by `delegate_core!`.
#[doc(hidden)]
pub struct FrameTicket {
    shared: Arc<Shared>,
    generation: u64,
}

/// Tells when the compositor wants the next frame of one surface.
///
/// At most one callback is in flight. Requests reuse the clock's shared
/// state: nothing is allocated per frame beyond the protocol object.
///
/// ```no_run
/// # use stilra_wlclient::{FrameClock, Source};
/// # use stilra_wlclient::wayland_client::protocol::wl_compositor::WlCompositor;
/// # struct App;
/// # stilra_wlclient::delegate_core!(App);
/// # stilra_wlclient::delegate_registry!(App);
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// # let (mut source, globals) = Source::<App>::connect()?;
/// # let queue = source.handle();
/// # let compositor: WlCompositor = globals.bind(&queue, 4)?;
/// # let surface = compositor.create_surface(&queue, ());
/// # let mut app = App;
/// let mut clock = FrameClock::new();
///
/// // Animating: draw only when the previous frame was shown.
/// if clock.ready() {
///     clock.request(&surface, &queue);
///     surface.commit();
/// }
///
/// source.blocking_dispatch(&mut app)?;
///
/// // New content replaces the animation: forget the outstanding callback.
/// clock.reset();
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct FrameClock {
    shared: Arc<Shared>,
}

impl FrameClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// No callback is outstanding: the next frame may be drawn.
    pub fn ready(&self) -> bool {
        !self.shared.pending.load(Ordering::Relaxed)
    }

    /// Ask for a callback with the surface's next commit. Does nothing while
    /// one is outstanding.
    pub fn request<D>(&mut self, surface: &WlSurface, queue: &QueueHandle<D>)
    where
        D: Dispatch<wl_callback::WlCallback, FrameTicket> + 'static,
    {
        if !self.ready() {
            return;
        }

        self.shared.pending.store(true, Ordering::Relaxed);

        let ticket = FrameTicket {
            shared: self.shared.clone(),
            generation: self.shared.generation.load(Ordering::Relaxed),
        };

        surface.frame(queue, ticket);
    }

    /// Ignore the outstanding callback and become ready.
    pub fn reset(&mut self) {
        self.shared.generation.fetch_add(1, Ordering::Relaxed);
        self.shared.pending.store(false, Ordering::Relaxed);
    }

    /// Compositor timestamp of the last completed frame, in milliseconds.
    pub fn time_ms(&self) -> u32 {
        self.shared.time_ms.load(Ordering::Relaxed)
    }
}

/// Callback done: the clock becomes ready unless it was reset meanwhile.
impl<D> Dispatch<wl_callback::WlCallback, FrameTicket, D> for FrameClock
where
    D: Dispatch<wl_callback::WlCallback, FrameTicket>,
{
    fn event(
        _: &mut D,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        ticket: &FrameTicket,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let wl_callback::Event::Done { callback_data } = event else {
            return;
        };

        let shared = &ticket.shared;

        if shared.generation.load(Ordering::Relaxed) != ticket.generation {
            return;
        }

        shared.time_ms.store(callback_data, Ordering::Relaxed);
        shared.pending.store(false, Ordering::Relaxed);
    }
}
