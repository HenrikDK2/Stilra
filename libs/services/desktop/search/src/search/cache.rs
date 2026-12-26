//! Shared plumbing for the persistent search indexes under `$XDG_CACHE_HOME/stilra-desktop`.
//!
//! Every record is a plain binary blob: little-endian integers and length-prefixed bytes.
//! A cache is only ever trusted after its stamps (device, inode, modification time) match.

use std::{
    ffi::OsStr,
    fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use stilra_os_api::{AtomicWrite, xdg};

/// Modification times this close to now may still change within the same clock tick.
const SETTLE_SECONDS: i64 = 2;

/// Identity and modification time of a file or directory.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Stamp {
    dev: u64,
    ino: u64,
    seconds: i64,
    nanos: i64,
    size: u64,
}

impl Stamp {
    fn put(&self, out: &mut Vec<u8>) {
        for value in [
            self.dev,
            self.ino,
            self.seconds as u64,
            self.nanos as u64,
            self.size,
        ] {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }

    fn take(reader: &mut Reader<'_>) -> Option<Self> {
        Some(Self {
            dev: reader.u64()?,
            ino: reader.u64()?,
            seconds: reader.u64()? as i64,
            nanos: reader.u64()? as i64,
            size: reader.u64()?,
        })
    }
}

/// What a path looked like when an index was built from it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum State {
    /// Changed so recently that a later change could keep the same stamp: never trusted.
    Unsettled,
    Absent,
    Stamped(Stamp),
}

impl State {
    /// The state of `path`. The size joins the stamp for files only (a directory's size is
    /// not stable).
    pub(super) fn of(path: &Path, with_size: bool) -> Self {
        let Ok(meta) = fs::metadata(path) else {
            return Self::Absent;
        };
        Self::from_metadata(&meta, with_size)
    }

    pub(super) fn opened(file: &fs::File, with_size: bool) -> Self {
        file.metadata().map_or(Self::Unsettled, |meta| {
            Self::from_metadata(&meta, with_size)
        })
    }

    fn from_metadata(meta: &fs::Metadata, with_size: bool) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64);

        if meta.mtime().saturating_add(SETTLE_SECONDS) > now {
            return Self::Unsettled;
        }

        Self::Stamped(Stamp {
            dev: meta.dev(),
            ino: meta.ino(),
            seconds: meta.mtime(),
            nanos: meta.mtime_nsec(),
            size: if with_size { meta.size() } else { 0 },
        })
    }

    /// Whether an index built under `self` still describes `current`.
    pub(super) fn holds(&self, current: &Self) -> bool {
        !matches!(self, Self::Unsettled) && self == current
    }

    pub(super) fn put(&self, out: &mut Vec<u8>) {
        match self {
            Self::Unsettled => out.push(0),
            Self::Absent => out.push(2),
            Self::Stamped(stamp) => {
                out.push(1);
                stamp.put(out);
            }
        }
    }

    pub(super) fn take(reader: &mut Reader<'_>) -> Option<Self> {
        match reader.u8()? {
            0 => Some(Self::Unsettled),
            2 => Some(Self::Absent),
            1 => Some(Self::Stamped(Stamp::take(reader)?)),
            _ => None,
        }
    }
}

pub(super) fn put_u32(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&(value as u32).to_le_bytes());
}

pub(super) fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_u32(out, bytes.len());
    out.extend_from_slice(bytes);
}

pub(super) fn put_path(out: &mut Vec<u8>, path: &Path) {
    put_bytes(out, path.as_os_str().as_bytes());
}

/// Cursor over a cache blob; every read fails closed on truncated input.
pub(super) struct Reader<'a> {
    data: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(super) fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.data.split_at_checked(count)?;
        self.data = rest;
        Some(head)
    }

    pub(super) fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    pub(super) fn u32(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize)
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    pub(super) fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = self.u32()?;
        self.take(length)
    }

    pub(super) fn text(&mut self) -> Option<&'a str> {
        std::str::from_utf8(self.bytes()?).ok()
    }

    pub(super) fn borrowed_path(&mut self) -> Option<&'a Path> {
        Some(Path::new(OsStr::from_bytes(self.bytes()?)))
    }

    pub(super) fn path(&mut self) -> Option<PathBuf> {
        self.borrowed_path().map(Path::to_path_buf)
    }

    /// A count that cannot exceed the bytes left (each item takes at least one byte).
    pub(super) fn count(&mut self) -> Option<usize> {
        self.u32().filter(|count| *count <= self.data.len())
    }

    /// Bytes not read yet.
    pub(super) fn left(&self) -> usize {
        self.data.len()
    }

    pub(super) fn done(&self) -> bool {
        self.data.is_empty()
    }
}

pub(super) fn cache_file(name: &str) -> Option<PathBuf> {
    Some(xdg::cache_home()?.join("stilra-desktop").join(name))
}

/// Replace `file` atomically; a failed write leaves the old cache. Only the user can read it:
/// it names their files and apps.
pub(super) fn store(file: &Path, bytes: &[u8]) -> io::Result<()> {
    sweep(file);
    AtomicWrite::private(file).without_sync().write(bytes)
}

/// Removes what writers of `file` left behind when their process ended in the middle: search
/// threads do not outlive the app. Never touches the file of a running process.
fn sweep(file: &Path) {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name().and_then(OsStr::to_str)) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let prefix = format!(".{name}.tmp-");
    let ended =
        |pid: u32| Path::new("/proc/self").exists() && !Path::new(&format!("/proc/{pid}")).exists();

    for entry in entries.flatten() {
        let left = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix(&prefix)?.split_once('-')?.0.parse().ok())
            .is_some_and(ended);

        if left {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_removes_what_ended_processes_left() {
        let dir = std::env::temp_dir().join(format!("stilra-cache-sweep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // A pid above the kernel's largest never runs; this process and pid 1 do.
        let ended = dir.join(".files.tmp-4194305-0");
        let kept = [
            format!(".files.tmp-{}-900", std::process::id()),
            ".files.tmp-1-0".into(),
            ".files.tmp-x-0".into(),
            ".index.bin.tmp-4194305-0".into(),
        ]
        .map(|name| dir.join(name));
        for path in kept.iter().chain([&ended]) {
            fs::write(path, b"half").unwrap();
        }

        store(&dir.join("files"), b"fresh").unwrap();
        assert!(!ended.exists());
        assert!(kept.iter().all(|path| path.exists()));
        assert_eq!(fs::read(dir.join("files")).unwrap(), b"fresh");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_retries_past_existing_temp_file_and_writes_atomically() {
        let dir = std::env::temp_dir().join(format!("stilra-cache-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("index.bin");
        let stale = dir.join(format!(".index.bin.tmp-{}-0", std::process::id()));
        fs::write(&stale, b"stale").unwrap();

        store(&target, b"fresh").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"fresh");
        assert_eq!(fs::read(&stale).unwrap(), b"stale");
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o777, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }
}
