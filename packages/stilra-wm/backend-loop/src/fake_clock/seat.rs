use wm_backend_display::startup;
use wm_backend_kms::devices::{self, Change, Devices};
use wm_input_ops::keys::KeyEntryState;

use std::{
    cell::RefCell,
    io,
    os::fd::{AsFd, OwnedFd},
    sync::mpsc::Sender,
};

use stilra_sys::event::{Poll, Timer};

pub(super) struct Fixture {
    devices: RefCell<Devices>,
    output: Option<OwnedFd>,
    awaiting_frame: bool,
    deadline: Option<Sender<()>>,
}

impl Fixture {
    pub fn start(poll: &Poll) -> io::Result<Option<Self>> {
        if stilra_sys::test_var!("WM_TEST_KMS_SEAT").is_none() {
            return Ok(None);
        }

        std::env::var("DBUS_SYSTEM_BUS_ADDRESS")
            .map_err(|_| io::Error::other("missing fixture bus"))?;
        let deadline = startup::deadline(crate::time_scale::for_backend("headless"))?;
        let mut devices = Devices::new()?;
        let output = devices.take_fixture()?;
        poll.watch(devices.seat.as_fd(), devices::TOKEN)?;

        Ok(Some(Self {
            devices: devices.into(),
            output: Some(output),
            awaiting_frame: true,
            deadline: Some(deadline),
        }))
    }

    pub fn presented(&mut self) {
        if std::mem::take(&mut self.awaiting_frame) {
            self.deadline.take();
            eprintln!("fake seat presented");
        }
    }

    pub fn has_events(&self) -> bool {
        self.devices.borrow().seat.has_events()
    }

    pub fn dispatch(
        &mut self,
        clock: &mut super::Clock,
        state: &mut wm_state::State,
        timer: &Timer,
    ) -> io::Result<()> {
        devices::changes(&self.devices, |change| {
            match change {
                Change::Pause { .. } => {
                    self.output.take();
                    clock.phase = wm_kms_api::phase::Phase::Paused;
                    clock.wake = None;
                    clock.cancel_callback_vblank(state)?;
                    timer.set_at(0)?;
                    state.reset_input();
                    super::note_pause(state);
                }
                Change::Resume(fd) => {
                    self.output = Some(fd);
                    self.awaiting_frame = true;
                    clock.resume(state);
                }
                Change::RemoveInput(_) | Change::RefreshInputs => {}
            }

            Ok(())
        })
        .map_err(|error| io::Error::other(error.to_string()))
    }
}
