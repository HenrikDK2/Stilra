//! Source ownership and IME forwarding over private Wayland connections.
use wm::testing::internals::input::focus::FocusStateApi as _;
use wm::testing::internals::input::keys::KeyEntryState as _;
use wm::testing::internals::input::ownership::OwnershipStateApi as _;
use wm::testing::internals::input::pointer::motion::PointerMotionState as _;
use wm_core::config::Config;
use wm_core::keymap::Mods;
use wm_core::layout::Rect;
use wm_window_ops::arrange::ArrangeState as _;

pub(crate) mod cursor;
pub(crate) mod drag;
pub(crate) mod fixture;
pub(crate) mod ime;
pub(crate) mod inhibit;
pub(crate) mod ordering;
pub(crate) mod ownership;
pub(crate) mod pass;
pub(crate) mod protocol;
pub(crate) mod reset;
pub(crate) mod routed;
pub(crate) mod xwayland;

use fixture::Fixture;
use protocol::*;

const KEY: u32 = 48;
const SHIFT: u32 = 42;
const LEFT: u32 = 0x110;
