//! Which folder a share was made for. A path alone would hand a new folder of
//! the same name to the people of the old one.
use std::{
    collections::HashSet,
    fs::{self, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
    time::UNIX_EPOCH,
};

use super::{Error, Export, accounts};

pub mod list;

/// Survives renames and reboots. The device number can change at boot, and
/// file systems reuse inode numbers, so the birth time tells reuses apart
/// where the file system keeps one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Identity {
    inode: u64,
    /// Seconds and nanoseconds since 1970.
    born: Option<(u64, u32)>,
}

impl Identity {
    pub fn of(meta: &Metadata) -> Self {
        let born = meta.created().ok();
        Self {
            inode: meta.ino(),
            born: born
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|age| (age.as_secs(), age.subsec_nanos())),
        }
    }

    /// Only the inode decides while either side has no birth time.
    pub fn same(self, other: Self) -> bool {
        self.inode == other.inode
            && match (self.born, other.born) {
                (Some(one), Some(two)) => one == two,
                _ => true,
            }
    }

    fn text(self) -> String {
        match self.born {
            Some((secs, nanos)) => format!("{}@{secs}.{nanos}", self.inode),
            None => self.inode.to_string(),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let (inode, born) = match text.split_once('@') {
            Some((inode, born)) => {
                let (secs, nanos) = born.split_once('.')?;
                (inode, Some((secs.parse().ok()?, nanos.parse().ok()?)))
            }
            None => (text, None),
        };
        let inode = inode.parse().ok()?;
        Some(Self { inode, born })
    }
}

/// The shared folder and its owner's home, as they were when it was shared.
/// The home tells an unmounted home apart from a deleted folder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Place {
    pub folder: Identity,
    pub home: Identity,
}

impl Place {
    /// Every check of [`accounts::target`] applies to the folder.
    pub fn read(uid: u32, path: &Path, home: &Path) -> io::Result<Self> {
        Ok(Self {
            folder: Identity::of(&accounts::folder(uid, path)?),
            home: Identity::of(&fs::symlink_metadata(home)?),
        })
    }

    pub(crate) fn text(self) -> String {
        format!("{} {}", self.folder.text(), self.home.text())
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (folder, home) = text.split_once(' ')?;
        Some(Self {
            folder: Identity::parse(folder)?,
            home: Identity::parse(home)?,
        })
    }
}

/// One entry of shares.conf with its folder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    pub export: Export,
    /// `None` for a share from before folders were recorded.
    pub place: Option<Place>,
}

/// What became of a shared folder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Standing {
    Here,
    /// There, but shared before folders were recorded.
    Unrecorded,
    /// Deleted, renamed or replaced, in a home that is really there.
    Gone,
    /// Neither can be told, such as while the home is not mounted.
    Unknown,
}

impl Record {
    pub fn standing(&self, uid: u32, home: &Path) -> Standing {
        let path = &self.export.path;
        let gone = match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => match (accounts::folder(uid, path), self.place) {
                (Err(_), _) => return Standing::Unknown,
                (Ok(_), None) => return Standing::Unrecorded,
                (Ok(now), Some(place)) if place.folder.same(Identity::of(&now)) => {
                    return Standing::Here;
                }
                (Ok(_), Some(_)) => true,
            },
            Ok(_) => true,
            Err(error) => matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ),
        };
        if gone && self.home_is_there(uid, home) {
            Standing::Gone
        } else {
            Standing::Unknown
        }
    }

    /// The home that held the folder, not the empty directory under an
    /// unmounted one.
    fn home_is_there(&self, uid: u32, home: &Path) -> bool {
        let Ok(meta) = fs::symlink_metadata(home) else {
            return false;
        };
        if !meta.is_dir() || meta.uid() != uid {
            return false;
        }
        match self.place {
            Some(place) => place.home.same(Identity::of(&meta)),
            None => {
                let read = |file| fs::read(file);
                match (read("/etc/fstab"), read("/proc/self/mountinfo")) {
                    (Ok(table), Ok(mounts)) => mounted(&table, &mounts, home),
                    (Err(e), Ok(_)) => e.kind() == io::ErrorKind::NotFound,
                    _ => false,
                }
            }
        }
    }
}

/// Whether every mount `/etc/fstab` promises at or above `home` is in place.
fn mounted(table: &[u8], mountinfo: &[u8], home: &Path) -> bool {
    let table = String::from_utf8_lossy(table);
    let mounts: HashSet<_> = stilra_os_files::mountinfo::parse(mountinfo)
        .map(|mount| mount.point)
        .collect();
    table
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_whitespace().nth(1))
        .filter(|point| point.starts_with('/') && home.starts_with(point))
        .all(|point| mounts.contains(Path::new(point)))
}

/// Whether `path` is a plain absolute path at or below `home`, with nothing
/// a comparison by component could read differently.
pub fn within(home: &Path, path: &str) -> Result<(), Error> {
    let plain = path.len() <= 4096
        && !path.chars().any(char::is_control)
        && path
            .strip_prefix('/')
            .is_some_and(|rest| rest.split('/').all(|part| !matches!(part, "" | "." | "..")));
    (plain && Path::new(path).starts_with(home))
        .then_some(())
        .ok_or(Error::Invalid)
}

#[cfg(test)]
mod tests;
