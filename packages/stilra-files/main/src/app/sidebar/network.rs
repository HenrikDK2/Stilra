use std::path::Path;

use files_ops::{devices::Drive, gvfs::GvfsDeviceType};
use stilra_sys::fs::Space;

use super::{Sidebar, devices};

pub(super) fn is_share(drive: &Drive) -> bool {
    drive.gvfs == Some(GvfsDeviceType::Smb) && !drive.points.is_empty()
}

pub(super) fn share(drive: &Drive) -> (&str, Option<&str>) {
    match &drive.smb {
        Some(label) => (&label.share, Some(&label.server)),
        None => (&drive.name, None),
    }
}

pub(super) fn connection_label(host: Option<&str>, compact: bool) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    match host {
        None => Cow::Borrowed("Connected"),
        Some(host) if compact => Cow::Borrowed(host),
        Some(host) => Cow::Owned(format!("Connected · {host}")),
    }
}

pub(super) struct Saved {
    pub entry: files_ops::network::Entry,
    pub detail: String,
}

impl Sidebar {
    pub(in crate::app) fn shared_folder(&self, path: &Path) -> bool {
        self.local_shares.iter().any(|share| share.path == path)
    }

    /// Folders directly in `folder` that this computer shares.
    pub(in crate::app) fn shared_names(&self, folder: &Path) -> Vec<std::ffi::OsString> {
        self.local_shares
            .iter()
            .filter(|share| share.path.parent() == Some(folder))
            .filter_map(|share| share.path.file_name().map(Into::into))
            .collect()
    }

    pub(in crate::app) fn mounted_shares(&self) -> Vec<files_ops::network::Location> {
        self.drives
            .iter()
            .filter(|drive| is_share(drive))
            .flat_map(|drive| &drive.points)
            .filter_map(|path| files_ops::gvfs::smb_location(path))
            .collect()
    }

    // Reconcile once per snapshot, outside layout and painting. A subfolder
    // bookmark remains useful even when its share root is already mounted.
    pub(super) fn refresh_saved_shares(&mut self) {
        // An existing file bookmark must resolve through its exact mount path,
        // even when a different account has connected to the same server.
        for bookmark in &mut self.bookmarks {
            if files_ops::gvfs::smb_location(&bookmark.path).is_some() {
                bookmark.available = self
                    .drives
                    .iter()
                    .filter(|drive| is_share(drive))
                    .flat_map(|drive| &drive.points)
                    .any(|point| bookmark.path.starts_with(point));
            }
        }
        let mounted = self.mounted_shares();
        self.visible_saved = self
            .saved_shares
            .iter()
            .filter_map(|entry| {
                let location = &entry.location;
                if location.relative_path().as_os_str().is_empty()
                    && mounted.iter().any(|root| root.same_share(location))
                {
                    return None;
                }
                let host = location.smb_authority()?;
                Some(Saved {
                    entry: entry.clone(),
                    detail: format!("Saved · {host}"),
                })
            })
            .collect();
    }

    pub(super) fn active_share(&self, path: &Path) -> Option<&Path> {
        let mount = self.current_mount(path);
        let local = self
            .local_shares
            .iter()
            .map(|s| s.path.as_path())
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.as_os_str().len());
        match mount {
            Some((drive, point)) if is_share(drive) => Some(point),
            Some((_, point)) => local.filter(|root| root.starts_with(point)),
            None => local,
        }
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
