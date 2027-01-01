use std::{fs::File, io};

use files_app_state::services::MountRefresh;

use super::{App, DEVICES_TOKEN};

impl App {
    pub(super) fn update_mounts(&mut self, file: &mut File) -> io::Result<()> {
        self.services.mount_refresh = MountRefresh::Pending(self.mounts.read(file)?);
        self.reset_thumbnails();

        Ok(())
    }

    pub(super) fn queue_mounts(&mut self, now: u64) {
        let app = &mut self.0;
        if app.services.gvfs_due.is_some_and(|due| now >= due) {
            app.services.gvfs_due = None;
            schedule_mount_refresh_state(app);
        }

        if let MountRefresh::Pending(mounts) = &mut app.services.mount_refresh {
            let mounts = std::mem::take(mounts);
            if mounts
                .iter()
                .any(|mount| mount.filesystem == "fuse.gvfsd-fuse")
                && let Some(link) = &app.services.gvfs
                && let Err(error) = link.start()
            {
                stilra_log::warn!("mounts", "files: gvfs mount watcher start failed: {error}");
            }

            super::queue_places_state(app);
            app.lanes.cancel(DEVICES_TOKEN);
            app.services
                .submit_devices(&mut app.lanes, mounts, &app.settings.hidden_mounts);
        }
    }
}

pub(in crate::app) fn schedule_mount_refresh_state(app: &mut files_app_state::App<App>) {
    app.services.mount_refresh = MountRefresh::Pending(app.mounts.snapshot());
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use crate::app::services::Services;
    use files_app_state::mounts::Mounts;
    use files_ops::{
        lanes::{Lanes, Priority},
        loader::Task,
    };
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
