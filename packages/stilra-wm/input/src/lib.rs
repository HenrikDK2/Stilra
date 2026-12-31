//! Compositor seat input: devices, keyboards and key routes, modifiers and
//! layouts, touch sequences, pointer space and cursor themes. A leaf below
//! `wm`: no `wm` types and no `State`. `wm` builds an [`InputContext`] from the
//! fields it owns and passes an [`InputSink`] for the Xwayland focus handover;
//! hooks into the rest of the compositor
//! (bindings, overview, drag and drop, IME) stay in `wm` around these calls.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap"
    )
)]

pub mod cursor;
pub mod cursor_theme;
pub mod devices;
pub mod focus;
pub mod hover;
pub mod keyboard;
pub mod keymap;
pub mod layouts;
pub mod ownership;
pub mod route;
pub mod seat;
pub mod source;
pub mod space;
pub mod touch;

use stilra_input::keys::KEY_CAPS_LOCK;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::trace::{Detail, Trace};
use wm_settings::config::Combo;

pub use keyboard::{KeyRoute, Keyboard};
pub use seat::Seat;

/// Lock (Caps Lock) bit in `wl_keyboard.modifiers` masks.
pub const LOCK_MODIFIER: u32 = 1 << 1;

/// Mod2 is the real modifier for Num Lock.
pub const NUM_LOCK_MODIFIER: u32 = 1 << 4;

/// What key routing reads of a compositor surface.
pub trait InputSurface {
    fn id(&self) -> u32;
    fn obj(&self) -> &WlSurface;
    fn mapped(&self) -> bool;
    /// The X11 window shown by this surface, if any.
    fn xwindow(&self) -> Option<u32>;
    /// Sorted combos an app rule passes to this surface.
    fn pass_combos(&self) -> &[Combo];
}

/// Seat routing state borrowed from the compositor root for one call.
pub struct InputContext<'a, H, S, D: Detail> {
    pub seat: &'a mut Seat<H>,
    pub serial: &'a mut u32,
    pub focused: Option<&'a WlSurface>,
    pub surfaces: &'a [S],
    pub trace: &'a mut Trace<D>,
}

/// Delivery the seat cannot do alone: the Xwayland focus handover.
pub trait InputSink {
    /// Offers a key to the Xwayland focus handover; `true` holds it back from clients.
    fn hold_xkey(
        &mut self,
        serial: u32,
        event: route::KeyEvent,
        lane: keyboard::KeyLane,
        mods: [u32; 4],
    ) -> bool;
}
