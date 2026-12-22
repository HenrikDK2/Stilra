use super::{
    Options, Plan,
    plan::{Found, Result, Wanted},
};
use std::{
    collections::HashMap,
    fs, io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::MetadataExt,
    },
    path::Path,
};

use stilra_login::{DeviceEvent, DeviceId, Seat};
use stilra_sys_display::{drm::Card, evdev::Device};

pub(crate) const TOKEN: u64 = (1 << 55) + 3;

pub(crate) struct Devices {
    pub seat: Seat,
    _console: stilra_sys_display::device::vt::ManagedConsole,
    card: Option<DeviceId>,
    /// The output of the session that left the display.
    pub(super) last: Option<Plan>,
    /// Every monitor seen so far, by the id of its output.
    monitors: wm_kms::heads::known::Monitors,
    inputs: HashMap<DeviceId, Option<OwnedFd>>,
}

/// Longest the compositor loop waits for one logind reply after startup (well under the
/// 200 ms-RT/10 s-watchdog budget of a stalled loop); a timeout fails that one call.
pub(super) const LOGIND_LOOP_TIMEOUT_NS: u64 = 1_000_000_000;
const _: () = assert!(LOGIND_LOOP_TIMEOUT_NS <= 1_000_000_000);

fn id(path: &Path) -> io::Result<DeviceId> {
    Ok(fs::metadata(path)?.rdev().into())
}

impl Devices {
    pub fn new() -> io::Result<Self> {
        let mut seat = Seat::acquire()?;
        seat.set_timeout(LOGIND_LOOP_TIMEOUT_NS);
        let console = stilra_sys_display::device::vt::ManagedConsole::guard(&seat)?;
        stilra_log::info!("logind", "seat acquired and VT console guarded");

        Ok(Self {
            seat,
            _console: console,
            card: None,
            last: None,
            monitors: Default::default(),
            inputs: HashMap::new(),
        })
    }

    pub fn release(self) -> io::Result<()> {
        drop(self.inputs);
        self.seat.release_control().inspect(|()| {
            stilra_log::info!("logind", "seat control released");
        })
    }

    pub fn discover(&mut self, options: &Options) -> Result<Option<Plan>> {
        let plan = Plan::discover(options, |path| {
            self.release_card()?;
            let device = id(path)?;
            stilra_log::info!("logind", device = device, path = path, "TakeDevice DRM");
            let fd = self.seat.take(device).inspect_err(|error| {
                if error.kind() == io::ErrorKind::NotFound {
                    stilra_log::info!("logind", device = device, "DRM device not ready");
                }
            })?;
            self.card = Some(device);
            Card::from_file(fd.into())
        })?;

        if plan.is_none() {
            self.release_card()?;
        }

        Ok(plan)
    }

    fn release_card(&mut self) -> io::Result<()> {
        if let Some(device) = self.card.take()
            && let Err(error) = self.seat.release(device)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }

        Ok(())
    }

    /// The monitor to go on with, `connector`'s if it is still there.
    pub fn resume(&self, options: &Options, fd: OwnedFd, connector: Option<u32>) -> Result<Plan> {
        Plan::discover_first(options, connector, self.reopen(fd))?
            .ok_or_else(|| "no matching connected output".into())
    }

    /// The `wanted` monitors of the card in use.
    pub(super) fn find(
        &self,
        options: &Options,
        card: &Card,
        wanted: &Wanted<'_>,
    ) -> Result<Option<Found>> {
        let fd = card.as_fd().try_clone_to_owned()?;
        let mut found = Plan::discover_all(options, wanted, self.reopen(fd))?;

        // All plans share one descriptor, whose events the loop reads.
        for plan in found.iter_mut().flat_map(|found| &mut found.lit) {
            plan.card = card.clone();
        }

        Ok(found)
    }

    /// Opens the card in use as `fd`, once, and no other one.
    fn reopen(&self, fd: OwnedFd) -> impl FnMut(&Path) -> io::Result<Card> {
        let mut file = Some(fd);

        move |path| {
            if Some(id(path)?) != self.card {
                return Err(io::ErrorKind::NotFound.into());
            }

            Card::from_file(file.take().ok_or(io::ErrorKind::NotFound)?.into())
        }
    }

    /// The output ids of the monitors that are connected now.
    pub(super) fn numbers(&mut self, connected: &[&Plan]) -> Vec<u32> {
        let seen: Vec<_> = connected.iter().map(|plan| plan.seen()).collect();
        self.monitors.numbers(&seen)
    }

    pub fn input(&mut self, path: &Path) -> io::Result<Device> {
        let device = id(path)?;

        if let std::collections::hash_map::Entry::Vacant(slot) = self.inputs.entry(device) {
            stilra_log::info!("logind", device = device, path = path, "TakeDevice input");
            slot.insert(self.seat.take_input_or_active_device(device)?);
        }

        let fd = self.inputs[&device]
            .as_ref()
            .ok_or(io::ErrorKind::WouldBlock)?;

        Device::from_file(fd.as_fd().try_clone_to_owned()?.into())
    }

    pub(super) fn take_fixture(&mut self) -> io::Result<OwnedFd> {
        let device = DeviceId(0, 0);
        let fd = self.seat.take(device)?;
        self.card = Some(device);

        Ok(fd)
    }

    pub fn is_card(&self, device: DeviceId) -> bool {
        self.card == Some(device)
    }

    pub fn update_input(&mut self, event: DeviceEvent) {
        match event {
            DeviceEvent::Pause(device, kind) if kind == "gone" => {
                self.inputs.remove(&device);
            }
            DeviceEvent::Pause(device, _) => {
                self.inputs.insert(device, None);
            }
            DeviceEvent::Resume(device, fd) => {
                self.inputs.insert(device, Some(fd));
            }
        }
    }
}

pub(super) enum Change {
    Pause { cooperative: bool },
    Resume(OwnedFd),
    RemoveInput(DeviceId),
    RefreshInputs,
}

pub(super) fn changes(
    devices: &std::cell::RefCell<Devices>,
    mut apply: impl FnMut(Change) -> Result<()>,
) -> Result<()> {
    let (events, failures) = {
        let mut devices = devices.borrow_mut();
        let events = devices.seat.events()?;

        (events, devices.seat.take_failures())
    };

    for (call, error) in failures {
        stilra_log::warn!("logind", call = call, "call failed: {error}");
    }

    for event in events {
        match &event {
            DeviceEvent::Pause(id, kind) => {
                stilra_log::info!("logind", device = id, kind = kind, "PauseDevice")
            }
            DeviceEvent::Resume(id, _) => stilra_log::info!("logind", device = id, "ResumeDevice"),
        }

        match event {
            DeviceEvent::Pause(id, kind) => {
                if devices.borrow().is_card(id) {
                    if kind == "gone" {
                        return Err("display device removed".into());
                    }

                    apply(Change::Pause {
                        cooperative: kind == "pause",
                    })?;
                } else {
                    apply(Change::RemoveInput(id))?;
                    devices
                        .borrow_mut()
                        .update_input(DeviceEvent::Pause(id, kind.clone()));
                }

                if kind == "pause" {
                    devices.borrow_mut().seat.paused(id)?;
                }
            }
            DeviceEvent::Resume(id, fd) if devices.borrow().is_card(id) => {
                apply(Change::Resume(fd))?
            }
            resume => {
                devices.borrow_mut().update_input(resume);
                apply(Change::RefreshInputs)?;
            }
        }
    }

    Ok(())
}

pub(crate) fn start<'a>(
    plan: Option<Plan>,
    devices: Option<&'a std::cell::RefCell<Devices>>,
    poll: &'a stilra_sys::event::Poll,
    watchdog: Option<&'a stilra_sys::event::StallWatchdog>,
) -> Result<Option<super::Session<'a>>> {
    let Some(devices) = devices else {
        return Ok(None);
    };

    poll.watch(devices.borrow().seat.as_fd(), TOKEN)?;
    let plan = plan.ok_or("missing output plan")?;
    let watchdog = watchdog.ok_or("missing display watchdog")?;
    Ok(Some(super::Session::new(plan, devices, poll, watchdog)?))
}

pub(crate) fn dispatch<'a>(
    devices: &'a std::cell::RefCell<Devices>,
    kms: &mut Option<super::Session<'a>>,
    options: &mut Options,
    poll: &'a stilra_sys::event::Poll,
    watchdog: &'a stilra_sys::event::StallWatchdog,
    state: &mut crate::state::State,
) -> Result<()> {
    changes(devices, |change| {
        match change {
            Change::Pause { cooperative } => {
                super::resume::leave(devices, kms, state, cooperative)?;
            }
            Change::RemoveInput(id) => {
                if let Some(active) = kms {
                    active.pause_input(id, state);
                }
            }
            Change::Resume(fd) => {
                // A lease that comes back twice starts over.
                super::resume::leave(devices, kms, state, false)?;
                *kms = Some(super::resume::resume(
                    (devices, poll, watchdog),
                    options,
                    state,
                    fd,
                )?);
            }
            Change::RefreshInputs => {
                if let Some(active) = kms {
                    active.reconcile_inputs(state)?;
                }
            }
        }

        Ok(())
    })
}
