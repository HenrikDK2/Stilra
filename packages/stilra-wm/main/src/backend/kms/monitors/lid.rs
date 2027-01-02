//! The lid of a laptop, read once a monitor is lit beside the built-in screen.
use crate::backend::kms::{devices::Devices, session::Session};
use std::{cell::RefCell, io, os::fd::AsFd};
use stilra_sys::event::Poll;
use stilra_sys_display::{device::lid_switches, evdev::Device};
use wm_kms::heads::lid::hidden;

/// Wakeup of the switch.
pub(super) const TOKEN: u64 = (1 << 55) + 10;

#[derive(Default)]
pub(super) enum Lid<'a> {
    #[default]
    Unread,
    /// The machine has none, or its switch cannot be read.
    Absent,
    Known(Switch<'a>),
}

pub(super) struct Switch<'a> {
    device: Device,
    closed: bool,
    poll: &'a Poll,
}

impl Drop for Switch<'_> {
    fn drop(&mut self) {
        // The seat keeps a descriptor of the device, and with it the watch.
        let _ = self.poll.unwatch(self.device.as_fd());
    }
}

impl<'a> Lid<'a> {
    pub(super) fn closed(&mut self, devices: &RefCell<Devices>, poll: &'a Poll) -> bool {
        if matches!(self, Self::Unread) {
            let found = Switch::open(devices, poll).unwrap_or_else(|error| {
                stilra_log::warn!("kms", "laptop lid: {error}");
                None
            });
            *self = found.map_or(Self::Absent, Self::Known);
        }

        matches!(self, Self::Known(switch) if switch.closed)
    }

    /// The switch reported something. Returns whether the lid moved.
    pub(super) fn moved(&mut self) -> bool {
        let Self::Known(switch) = self else {
            return false;
        };

        match switch.read() {
            Ok(closed) => std::mem::replace(&mut switch.closed, closed) != closed,
            Err(error) => {
                stilra_log::warn!("kms", "laptop lid: {error}");
                *self = Self::Absent;
                true
            }
        }
    }
}

impl<'a> Switch<'a> {
    fn open(devices: &RefCell<Devices>, poll: &'a Poll) -> io::Result<Option<Self>> {
        let Some(path) = lid_switches()?.into_iter().next() else {
            return Ok(None);
        };
        let device = devices.borrow_mut().input(&path)?;
        let closed = device.lid_closed()?;
        poll.watch(device.as_fd(), TOKEN)?;

        Ok(Some(Self {
            device,
            closed,
            poll,
        }))
    }

    fn read(&self) -> io::Result<bool> {
        let mut events = [Default::default(); 8];

        loop {
            match self.device.read_events(&mut events) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }

        self.device.lid_closed()
    }
}

impl Session<'_> {
    pub(super) fn lit(&self) -> Vec<(u32, String)> {
        self.heads()
            .map(|head| (head.output, head.plan.name.clone()))
            .collect()
    }

    /// Those of the `lit` monitors that a closed lid hides.
    pub(super) fn behind_lid(
        &mut self,
        lit: &[(u32, String)],
        devices: &RefCell<Devices>,
    ) -> Vec<u32> {
        let names = || lit.iter().map(|(_, name)| name.as_str());
        let outputs: Vec<u32> = lit
            .iter()
            .filter(|(_, name)| hidden(name, names()))
            .map(|(output, _)| *output)
            .collect();

        if outputs.is_empty() || !self.monitors.lid.closed(devices, self.poll) {
            return Vec::new();
        }

        outputs
    }
}
