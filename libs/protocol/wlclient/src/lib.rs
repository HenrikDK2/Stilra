//! Wayland client building blocks: globals, outputs, shared-memory buffers,
//! layer and xdg surfaces, frame pacing and event-loop integration.
//!
//! The app owns its event loop. [`Source`] exposes the connection fd plus
//! prepare/dispatch steps so the app can poll Wayland beside its own fds;
//! [`Deadline`] is a timer for the same poll.
//!
//! [`Seat`] delivers pointer and keyboard events (keymap, repeat) to a [`SeatHandler`].
//!
//! Protocol mechanics (acks, ping/pong, buffer release, version checks)
//! live here. Apps implement small handler traits ([`OutputHandler`],
//! [`LayerHandler`], [`XdgHandler`]) for the events they react to, and route
//! the protocol objects to this crate with the `delegate_*` macros.
//!
//! Dispatch paths allocate nothing: per-object state lives in atomics
//! allocated once when the object is created.
//!
//! ```no_run
//! use stilra_wlclient::{FrameClock, Globals, LayerHandler, LayerSurface, Size, SlotRing, Source};
//! use stilra_wlclient::layer::{Anchor, Layer};
//! use stilra_wlclient::wayland_client::protocol::wl_shm::Format;
//!
//! #[derive(Default)]
//! struct App {
//!     size: Option<Size>,
//! }
//!
//! impl LayerHandler for App {
//!     type Key = ();
//!
//!     fn layer_configure(&mut self, _: (), size: Size) {
//!         self.size = Some(size);
//!     }
//!
//!     fn layer_closed(&mut self, _: ()) {}
//! }
//!
//! stilra_wlclient::delegate_core!(App);
//! stilra_wlclient::delegate_registry!(App);
//! stilra_wlclient::delegate_layer!(App);
//!
//! # fn main() -> Result<(), stilra_wlclient::Error> {
//! let (mut source, globals) = Source::<App>::connect()?;
//! let queue = source.handle();
//! let compositor = globals.bind(&queue, 4)?;
//! let shell = globals.bind(&queue, 4)?;
//! let shm = globals.bind(&queue, 1)?;
//! let layer = LayerSurface::builder(Layer::Background)
//!     .anchor(Anchor::all())
//!     .build(&compositor, &shell, &queue, ());
//! let mut ring = SlotRing::<()>::new(Format::Xrgb8888);
//! let mut app = App::default();
//!
//! while app.size.is_none() {
//!     source.blocking_dispatch(&mut app)?;
//! }
//!
//! let size = app.size.unwrap();
//!
//! if let Some(slot) = ring.acquire(&shm, &queue, size)? {
//!     slot.memory().copy_pixels(0, &vec![0xff00_0000; size.area()]);
//!     slot.attach(layer.surface());
//!     layer.surface().commit();
//! }
//! # let _ = FrameClock::new();
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

pub mod panel_protocol;
mod private_display;
pub use private_display::connect_private_display;

mod buffered_surface;
mod client_wait;
pub mod clipboard;
pub mod data_transfer;
mod deadline;
mod delegate;
mod error;
mod frame;
mod globals;
pub use wayland_protocols::wp::cursor_shape::v1::client as cursor_shapes;
pub mod layer;
pub mod lock;
mod output;
pub mod scale;
pub mod seat;
mod shm;
mod shm_pool;
mod size;
mod source;
pub mod still;
mod test_dispatch;
pub mod xdg;

pub use buffered_surface::{BufferedFrame, BufferedSurface, BufferedSurfaceBuilder, SurfaceDamage};
pub use client_wait::{ClientWait, Wake};
pub use deadline::Deadline;
pub use error::Error;
pub use frame::{FrameClock, FrameTicket};
pub use globals::Globals;
pub use layer::{LayerData, LayerHandler, LayerSurface};
pub use lock::{LockHandler, LockSurface, SessionLock};
pub use output::{Output, OutputHandler, OutputId, Outputs};
pub use seat::{
    BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, KeyEvent, KeyMods, PinchPhase, PointerEvent, Seat,
    SeatBuilder, SeatHandler,
};

pub use scale::{Scale, ScaleHandler, Scaling, SurfaceScale};
pub use shm::{BufferData, Slot, SlotRing};
pub use shm_pool::ShmPool;
pub use size::Size;
pub use source::Source;
pub use xdg::{Configure, Popup, Window, XdgData, XdgHandler};

/// The app's poll and clock, so apps need no direct `stilra-sys` dependency.
pub use stilra_sys::{event::Poll, time::monotonic_ns};

/// Re-exported so apps and the `delegate_*` macros name the same crate version.
pub use stilra_keymap::keysyms;
pub use wayland_client;
pub use wayland_protocols;
pub use wayland_protocols_wlr;
pub mod activation;
