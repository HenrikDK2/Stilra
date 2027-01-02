//! The input devices of the session, opened through the login service.
use crate::SeatHost;
pub mod read;
pub mod release;
pub mod route;
use std::{cell::RefCell, io, marker::PhantomData, path::Path};
use stilra_sys::{event::Poll, inotify::DirectoryWatch};
use stilra_sys_display::evdev;
use wm_backend_kms::{devices, routed::Routed};
use wm_input::key_state;

pub const TOKEN: u64 = 1 << 55;
pub const DIRECTORY: &str = "/dev/input";

pub fn watch(poll: &Poll) -> io::Result<DirectoryWatch> {
    wm_input::nodes::watch_nodes(poll, Path::new(DIRECTORY), TOKEN)
}

pub struct KeyboardPointer {
    pub is_keyboard: bool,
    pub typing_keyboard: bool,
    pub path: std::path::PathBuf,
    pub node: wm_input::nodes::Node,
    pub device: evdev::Device,
    pub keys: key_state::KeyState,
    pub incomplete_frame: bool,
    /// Set for devices decoded by `input_devices` instead of inline.
    pub routed: Option<Routed>,
}

pub struct Seat<'a, H> {
    pub devices: &'a RefCell<devices::Devices>,
    pub poll: &'a Poll,
    pub inputs: Vec<Option<KeyboardPointer>>,
    pub hotplug: DirectoryWatch,
    pub held: key_state::Held,
    pub vt_keys: u16,
    /// A device that was there could not be opened. No event announces it again.
    pub short: bool,
    host: PhantomData<H>,
}

impl<'a, H: SeatHost> Seat<'a, H> {
    pub fn new(devices: &'a RefCell<devices::Devices>, poll: &'a Poll) -> io::Result<Self> {
        Ok(Self {
            devices,
            poll,
            inputs: vec![],
            hotplug: watch(poll)?,
            held: [0; evdev::KEY_COUNT],
            vt_keys: 0,
            short: false,
            host: PhantomData,
        })
    }
}
