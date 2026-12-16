//! Source ownership and IME forwarding over private Wayland connections.
use super::*;

mod cursor;
mod drag;
mod fixture;
mod ime;
mod inhibit;
mod ordering;
mod ownership;
mod pass;
mod protocol;
mod reset;
mod routed;
mod xwayland;

use fixture::Fixture;
use protocol::*;

const KEY: u32 = 48;
const SHIFT: u32 = 42;
const LEFT: u32 = 0x110;
