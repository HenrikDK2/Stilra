//! Notices from the kernel that a monitor was plugged, unplugged or lost its link.
use std::os::fd::AsFd;
use stilra_sys::event::Poll;
use stilra_sys_display::device::DrmMonitor;

pub(super) const TOKEN: u64 = (1 << 55) + 5;

/// Without the watch, timers still find a connector that a wake or a resume waits for.
pub(super) struct Connectors(Option<DrmMonitor>);

impl Connectors {
    pub(super) fn watch(poll: &Poll) -> Self {
        let watched = DrmMonitor::subscribe()
            .and_then(|monitor| poll.watch(monitor.as_fd(), TOKEN).map(|()| monitor))
            .inspect_err(|error| stilra_log::warn!("kms", "connector watch: {error}"));

        Self(watched.ok())
    }

    /// Whether the kernel reported a change since the last call.
    pub(super) fn changed(&mut self, poll: &Poll) -> bool {
        let Some(monitor) = &self.0 else {
            return false;
        };

        match monitor.changed() {
            Ok(changed) => changed,
            Err(error) => {
                stilra_log::warn!("kms", "connector watch read: {error}");
                let _ = poll.unwatch(monitor.as_fd());
                self.0 = None;
                false
            }
        }
    }
}
