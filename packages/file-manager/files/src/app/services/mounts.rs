use std::{fs::File, io};

use files_ops::{
    lanes::{Lanes, Priority},
    loader::Task,
};
use stilra_os::mountinfo::Mount;

use super::{App, DEVICES_TOKEN, Services};
use crate::app::Mounts;

#[derive(Default)]
pub(super) enum MountRefresh {
    #[default]
    Idle,
    Pending(Vec<Mount>),
    RetryDevices,
}

impl Services {
    fn submit_devices(&mut self, lanes: &mut Lanes, mounts: Vec<Mount>, hidden: &[String]) {
        self.mount_refresh = if lanes.load(
            DEVICES_TOKEN,
            None,
            Priority::Visible,
            Task::Devices(mounts, hidden.to_vec()),
        ) {
            MountRefresh::Idle
        } else {
            MountRefresh::RetryDevices
        };
    }

    // A loader completion can free capacity. Retry only the rejected device
    // scan, leaving newer mount events to run their full refresh below.
    pub(super) fn retry_devices(&mut self, lanes: &mut Lanes, mounts: &Mounts, hidden: &[String]) {
        if matches!(self.mount_refresh, MountRefresh::RetryDevices) {
            self.submit_devices(lanes, mounts.snapshot(), hidden);
        }
    }
}

impl App {
    pub(super) fn update_mounts(&mut self, file: &mut File) -> io::Result<()> {
        self.services.mount_refresh = MountRefresh::Pending(self.mounts.read(file)?);
        self.reset_thumbnails();

        Ok(())
    }

    pub(in crate::app) fn schedule_mount_refresh(&mut self) {
        self.services.mount_refresh = MountRefresh::Pending(self.mounts.snapshot());
    }

    pub(super) fn queue_mounts(&mut self, now: u64) {
        if self.services.gvfs_due.is_some_and(|due| now >= due) {
            self.services.gvfs_due = None;
            self.schedule_mount_refresh();
        }

        if let MountRefresh::Pending(mounts) = &mut self.services.mount_refresh {
            let mounts = std::mem::take(mounts);
            if mounts
                .iter()
                .any(|mount| mount.filesystem == "fuse.gvfsd-fuse")
                && let Some(link) = &self.services.gvfs
            {
                let _ = link.start();
            }

            self.queue_places();
            self.lanes.cancel(DEVICES_TOKEN);
            self.services
                .submit_devices(&mut self.lanes, mounts, &self.settings.hidden_mounts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use stilra_sys::inotify::DirectoryWatch;

    #[test]
    fn rejected_device_scan_retries_once_when_capacity_returns() {
        let watch = Arc::new(DirectoryWatch::new(&[]).unwrap());
        let (mut lanes, _replies) = Lanes::new(watch).unwrap();
        let mut services = Services::default();
        let mounts = Mounts::default();
        // Fill the real visible queue without dispatching any work.
        let enqueue =
            |lanes: &mut Lanes, token| lanes.load(token, None, Priority::Visible, Task::TimeZone);
        assert!(enqueue(&mut lanes, 2));
        assert!((0..256).any(|_| !enqueue(&mut lanes, 3)));
        services.submit_devices(&mut lanes, vec![], &[]);
        assert!(matches!(services.mount_refresh, MountRefresh::RetryDevices));
        services.retry_devices(&mut lanes, &mounts, &[]);
        assert!(matches!(services.mount_refresh, MountRefresh::RetryDevices));

        lanes.cancel(2);
        services.retry_devices(&mut lanes, &mounts, &[]);
        assert!(matches!(services.mount_refresh, MountRefresh::Idle));
        assert!(!enqueue(&mut lanes, 2));
        lanes.cancel(DEVICES_TOKEN);
        services.retry_devices(&mut lanes, &mounts, &[]);
        assert!(enqueue(&mut lanes, 2));

        services.submit_devices(&mut lanes, vec![], &[]);
        services.mount_refresh = MountRefresh::Pending(vec![]);
        lanes.cancel(2);
        services.retry_devices(&mut lanes, &mounts, &[]);
        assert!(matches!(services.mount_refresh, MountRefresh::Pending(_)));
        assert!(enqueue(&mut lanes, 2));
    }
}
