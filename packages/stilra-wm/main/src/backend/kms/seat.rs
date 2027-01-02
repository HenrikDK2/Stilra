//! The input devices of the session, opened through the login service.
pub(crate) mod read;
mod release;
use super::{devices, hotplug, routed::Routed};
use std::{cell::RefCell, io};
use stilra_sys::{event::Poll, inotify::DirectoryWatch};
use stilra_sys_display::evdev;
use wm_input::key_state;

pub(super) struct KeyboardPointer {
    pub is_keyboard: bool,
    pub typing_keyboard: bool,
    pub path: std::path::PathBuf,
    pub node: hotplug::Node,
    pub device: evdev::Device,
    pub keys: key_state::KeyState,
    pub incomplete_frame: bool,
    /// Set for devices decoded by `input_devices` instead of inline.
    pub routed: Option<Routed>,
}

pub(super) struct Seat<'a> {
    pub devices: &'a RefCell<devices::Devices>,
    pub poll: &'a Poll,
    pub inputs: Vec<Option<KeyboardPointer>>,
    pub hotplug: DirectoryWatch,
    pub held: key_state::Held,
    pub vt_keys: u16,
    /// A device that was there could not be opened. No event announces it again.
    pub short: bool,
}

impl<'a> Seat<'a> {
    pub fn new(devices: &'a RefCell<devices::Devices>, poll: &'a Poll) -> io::Result<Self> {
        Ok(Self {
            devices,
            poll,
            inputs: vec![],
            hotplug: hotplug::watch(poll)?,
            held: [0; evdev::KEY_COUNT],
            vt_keys: 0,
            short: false,
        })
    }
}
