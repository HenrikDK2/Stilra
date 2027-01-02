//! Fake input devices for flows; the FIFO reader is `wm_input::source`.

use crate::input_devices::apply::DeviceApplyState as _;
use std::io;
use stilra_sys::event::Poll;
pub use wm_input::source::*;
use wm_state::State;

pub trait DeviceSourceState {
    /// Opens the fake devices of `WM_TEST_EVDEV`, if set.
    fn open_fake_input(&mut self, poll: &Poll) -> io::Result<()>;

    fn read_fake_input(&mut self, token: u64) -> io::Result<()>;
}

impl DeviceSourceState for State {
    fn open_fake_input(&mut self, poll: &Poll) -> io::Result<()> {
        self.seat.fake_input =
            FakeDevices::open(poll, |name, spec| self.add_input_device(name, spec))?;

        Ok(())
    }

    fn read_fake_input(&mut self, token: u64) -> io::Result<()> {
        let Some(mut fake) = self.seat.fake_input.take() else {
            return Ok(());
        };

        let result = fake.ready(token, |id, records| self.device_records(id, records));
        self.seat.fake_input = Some(fake);

        result
    }
}
