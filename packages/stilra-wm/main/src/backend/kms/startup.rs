use std::{
    cell::RefCell,
    io,
    os::fd::AsFd,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use stilra_sys::event::{Poll, Signals};
use stilra_sys_display::device::DrmMonitor;

use super::{Options, Plan, devices::Devices, plan::Result};

#[derive(Default)]
pub(crate) struct Startup {
    pub devices: Option<RefCell<Devices>>,
    pub plan: Option<Plan>,
    pub deadline: Option<Sender<()>>,
}

impl Startup {
    pub fn prepare(
        backend: &str,
        options: &Options,
        signals: &Signals,
        scale: u32,
    ) -> Result<Option<Self>> {
        if backend != "kms" {
            return Ok(Some(Self::default()));
        }

        let mut devices = Devices::new()?;
        let Some(plan) = wait_for_output(&mut devices, options, signals)? else {
            return Ok(None);
        };

        Ok(Some(Self {
            devices: Some(RefCell::new(devices)),
            plan: Some(plan),
            deadline: Some(deadline(scale)?),
        }))
    }
}

fn wait_for_output(
    devices: &mut Devices,
    options: &Options,
    signals: &Signals,
) -> Result<Option<Plan>> {
    const TERMINATION: u64 = 0;
    const HOTPLUG: u64 = 1;

    // Subscribe before the first scan so that devices arriving during discovery
    // also cause a rescan.
    let monitor = DrmMonitor::subscribe()?;

    if let Some(plan) = devices.discover(options)? {
        return Ok(Some(plan));
    }

    let poll = Poll::new()?;
    poll.watch(signals.termination.as_fd(), TERMINATION)?;
    poll.watch(monitor.as_fd(), HOTPLUG)?;
    stilra_log::info!("kms", "waiting for a connected DRM output");

    while poll.wait()? == HOTPLUG {
        if monitor.changed()?
            && let Some(plan) = devices.discover(options)?
        {
            return Ok(Some(plan));
        }
    }

    Ok(None)
}

/// Dropping the sender after the first page flip disarms the absolute deadline.
pub fn deadline(scale: u32) -> io::Result<Sender<()>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("first-present".into())
        .spawn(move || {
            if receiver.recv_timeout(Duration::from_secs(10) / scale)
                == Err(RecvTimeoutError::Timeout)
            {
                stilra_log::fatal(
                    "Stilra startup watchdog: no output presented within startup deadline",
                );
                std::process::exit(1);
            }
        })?;

    Ok(sender)
}
