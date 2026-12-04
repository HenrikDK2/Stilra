//! `org.freedesktop.impl.portal.Screenshot` v3 stub. Screenshot and PickColor
//! answer response 2 until slice S14 adds stills and the PNG encoder.
use crate::screencast::response_other;
use shared_dbus::{Interface, Message, Value};

pub const INTERFACE: &str = "org.freedesktop.impl.portal.Screenshot";

/// Screen, window and area, matching the picker tabs.
const TARGETS: u32 = 7;
const VERSION: u32 = 3;

pub fn interface() -> Interface {
    let mut interface = Interface::default();

    interface.property("AvailableTargets", Value::U32(TARGETS), false);
    interface.property("version", Value::U32(VERSION), false);

    interface
}

/// Reply to any Screenshot method call from the frontend.
pub fn call(call: &Message) -> Message {
    response_other(call)
}
