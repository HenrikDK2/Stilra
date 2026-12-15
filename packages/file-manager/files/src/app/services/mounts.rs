use std::{fs::File, io};

use files_ops::{lanes::Priority, loader::Task};

use super::{App, DEVICES_TOKEN};

impl App {
    pub(super) fn update_mounts(&mut self, file: &mut File) -> io::Result<()> {
        self.services.pending_mounts = Some(self.mounts.read(file)?);
        self.reset_thumbnails();

        Ok(())
    }

    pub(in crate::app) fn schedule_mount_refresh(&mut self) {
        self.services.pending_mounts = Some(self.mounts.snapshot());
    }

    pub(super) fn queue_mounts(&mut self, now: u64) {
        if self.services.gvfs_due.is_some_and(|due| now >= due) {
            self.services.gvfs_due = None;
            self.schedule_mount_refresh();
        }

        if let Some(mounts) = self.services.pending_mounts.take() {
            if mounts
                .iter()
                .any(|mount| mount.filesystem == "fuse.gvfsd-fuse")
                && let Some(link) = &self.services.gvfs
            {
                let _ = link.start();
            }

            self.queue_places();
            self.lanes.cancel(DEVICES_TOKEN);
            self.lanes.load(
                DEVICES_TOKEN,
                None,
                Priority::Visible,
                Task::Devices(mounts, self.settings.hidden_mounts.clone()),
            );
        }
    }
}
