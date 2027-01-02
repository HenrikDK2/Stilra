//! Waiting for a display before there is a compositor to show on it.

use std::{
    io,
    os::fd::AsFd,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};
use stilra_sys::event::{Poll, Signals, Timer};
use stilra_sys_display::device::DrmMonitor;
use wm_kms_plan::plan::Result;

/// Runs `discover` until it finds an output to show on, rescanning on DRM hotplug; `None`
/// when the process is told to end first.
pub fn wait_for_output<P>(
    signals: &Signals,
    mut discover: impl FnMut() -> Result<Option<P>>,
) -> Result<Option<P>> {
    const TERMINATION: u64 = 0;
    const HOTPLUG: u64 = 1;
    const RESCAN: u64 = 2;
    // The kernel reports a connector change only against its cached status, and each
    // discovery's forced probe refreshes that cache, so the uevent for a connector that
    // became ready between two probes (virtio-gpu's asynchronous display info) can be
    // suppressed. Like the kernel's own output polling, rescan while no output is connected.
    const RESCAN_NS: u64 = 250_000_000;

    // Subscribe before the first scan so that devices arriving during discovery
    // also cause a rescan.
    let monitor = DrmMonitor::subscribe()?;

    if let Some(plan) = discover()? {
        return Ok(Some(plan));
    }

    let poll = Poll::new()?;
    poll.watch(signals.termination.as_fd(), TERMINATION)?;
    poll.watch(monitor.as_fd(), HOTPLUG)?;
    let mut rescan = Timer::registered(&poll, RESCAN)?;
    rescan.set(RESCAN_NS)?;
    stilra_log::info!("kms", "waiting for a connected DRM output");

    loop {
        let due = match poll.wait()? {
            HOTPLUG => monitor.changed()?,
            RESCAN => {
                rescan.consume()?;
                rescan.set(RESCAN_NS)?;
                true
            }
            _ => break,
        };

        if due && let Some(plan) = discover()? {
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
