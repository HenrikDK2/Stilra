use std::path::Path;

use files_ops::{devices::Drive, gvfs::GvfsDeviceType};
use stilra_sys::fs::Space;

use super::{Sidebar, devices};

pub(super) fn is_share(drive: &Drive) -> bool {
    drive.gvfs == Some(GvfsDeviceType::Smb) && !drive.points.is_empty()
}

impl Sidebar {
    pub(super) fn share<'a>(&self, drive: &'a Drive) -> (&'a str, Option<&'a str>) {
        let Some(label) = &drive.smb else {
            return (&drive.name, None);
        };
        let duplicate = self.drives.iter().any(|other| {
            is_share(other)
                && other.points != drive.points
                && other
                    .smb
                    .as_ref()
                    .is_some_and(|smb| smb.share == label.share)
        });
        (&label.share, duplicate.then_some(label.server.as_str()))
    }

    pub(super) fn active_share(&self, path: &Path) -> Option<&Path> {
        let (drive, point) = self.current_mount(path)?;
        is_share(drive).then_some(point)
    }

    // Resolve the mount before looking up readings. A missing remote reading
    // must not make the share appear to have the system volume's free space.
    fn current_mount(&self, path: &Path) -> Option<(&Drive, &Path)> {
        self.drives
            .iter()
            .flat_map(|drive| {
                drive
                    .points
                    .iter()
                    .map(move |point| (drive, point.as_path()))
            })
            .filter(|(_, point)| path.starts_with(point))
            .max_by_key(|(_, point)| point.as_os_str().len())
    }

    pub(in crate::app) fn current_space(&self, path: &Path) -> Option<(&str, Option<Space>)> {
        let (drive, _) = self.current_mount(path)?;
        let space = devices::sum(drive, &self.spaces);
        if is_share(drive) {
            return Some((&drive.name, space.filter(|space| space.total > 0)));
        }
        Some((devices::name(drive, &self.spaces), Some(space?)))
    }
}

#[cfg(test)]
mod tests;
