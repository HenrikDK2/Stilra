//! Per-batch cache for mount tables, effective UID, and canonicalized ancestor
//! directories so batch Copy/Move/Trash operations avoid re-reading `/proc` and
//! re-calling `canonicalize()` on every item.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use stilra_os_files::mountinfo::Mount;

const MAX_CANONICAL_ENTRIES: usize = 256;

#[derive(Default)]
pub struct BatchCache {
    mounts: Option<io::Result<Vec<Mount>>>,
    runtime_dir: Option<Option<PathBuf>>,
    effective_uid: Option<u32>,
    canonical: HashMap<PathBuf, PathBuf>,
}

impl BatchCache {
    pub fn with_mounts(mountinfo: &str) -> Self {
        Self {
            mounts: Some(Ok(
                stilra_os_files::mountinfo::parse(mountinfo.as_bytes()).collect()
            )),
            ..Self::default()
        }
    }

    pub fn effective_uid(&mut self) -> io::Result<u32> {
        if let Some(uid) = self.effective_uid {
            return Ok(uid);
        }
        let uid = super::trash::effective_uid()?;
        self.effective_uid = Some(uid);
        Ok(uid)
    }

    pub fn mounts(&mut self) -> io::Result<&[Mount]> {
        let entry = self.mounts.get_or_insert_with(|| {
            fs::read("/proc/self/mountinfo")
                .map(|raw| stilra_os_files::mountinfo::parse(&raw).collect())
        });
        match entry {
            Ok(mounts) => Ok(mounts.as_slice()),
            Err(error) => Err(io::Error::new(error.kind(), error.to_string())),
        }
    }

    fn runtime_dir(&mut self) -> Option<&Path> {
        self.runtime_dir
            .get_or_insert_with(stilra_os_api::xdg::runtime_dir)
            .as_deref()
    }

    pub fn canonicalize_dir(&mut self, dir: &Path) -> io::Result<PathBuf> {
        if let Some(cached) = self.canonical.get(dir) {
            return Ok(cached.clone());
        }
        let canonical = dir.canonicalize()?;
        if self.canonical.len() < MAX_CANONICAL_ENTRIES {
            self.canonical.insert(dir.to_owned(), canonical.clone());
        }
        Ok(canonical)
    }

    pub fn canonicalize_parent(&mut self, path: &Path) -> io::Result<PathBuf> {
        let (parent, name) = path
            .parent()
            .zip(path.file_name())
            .ok_or_else(|| io::Error::other("Missing file name"))?;
        Ok(self.canonicalize_dir(parent)?.join(name))
    }

    fn resolve_for_mount(&mut self, path: &Path) -> Option<PathBuf> {
        // Non-symlink entries and not-yet-created destinations share their
        // parent's canonical path. Symlinks fall back to ancestor resolution so
        // a symlink into a FUSE mount is still detected.
        let is_symlink = fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink());
        if !is_symlink
            && let (Some(parent), Some(name)) = (path.parent(), path.file_name())
            && !parent.as_os_str().is_empty()
            && let Ok(canonical) = self.canonicalize_dir(parent)
        {
            return Some(canonical.join(name));
        }

        let mut ancestor = path;
        loop {
            let candidate = if ancestor.as_os_str().is_empty() {
                Path::new(".")
            } else {
                ancestor
            };
            if let Ok(canonical) = self.canonicalize_dir(candidate) {
                return Some(canonical.join(path.strip_prefix(ancestor).ok()?));
            }
            ancestor = ancestor.parent()?;
        }
    }

    pub fn is_virtual_fs(&mut self, path: &Path) -> bool {
        let resolved = self.resolve_for_mount(path);
        if let Err(err) = self.mounts() {
            stilra_log::debug!(
                "files-ops",
                error = err,
                "failed reading mountinfo for virtual-fs check"
            );
        }
        let runtime = self.runtime_dir().map(Path::to_owned);
        let mounts = self
            .mounts
            .as_ref()
            .and_then(|res| res.as_ref().ok())
            .map(Vec::as_slice);
        files_devices::is_virtual_fs_in_mounts(
            path,
            mounts,
            runtime.as_deref(),
            resolved.as_deref(),
        )
    }

    pub fn is_either_virtual_fs(&mut self, first: &Path, second: &Path) -> bool {
        self.is_virtual_fs(first) || self.is_virtual_fs(second)
    }

    pub fn refuse_mounts(&mut self, path: &Path) -> io::Result<()> {
        if !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()) {
            return Ok(());
        }
        let mounts = self.mounts()?;
        stilra_os_files::file_tree::refuse_mounts_with(path, mounts)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn batch_cache_reuses_mounts_uid_and_canonical_dirs_and_fails_closed_on_empty_mounts() {
        let mut cache = BatchCache::default();
        let uid1 = cache.effective_uid().unwrap();
        let uid2 = cache.effective_uid().unwrap();
        assert_eq!(uid1, uid2);

        let dir = std::env::temp_dir();
        let first = cache.canonicalize_dir(&dir).unwrap();
        let second = cache.canonicalize_dir(&dir).unwrap();
        assert_eq!(first, second);
        assert!(cache.canonical.contains_key(&dir));

        cache.mounts = Some(Ok(Vec::new()));
        assert!(cache.refuse_mounts(&dir).is_err());
    }
}
