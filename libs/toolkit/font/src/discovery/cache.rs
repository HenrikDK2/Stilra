//! On-disk font index: the face names plus the directory tree they came from.
//!
//! A warm start stats every cached directory and loads the records when none
//! changed. Adding, removing or renaming a font changes its directory's mtime
//! (and a replaced profile or store root changes the directory's inode), so
//! mutable files still need individual stamps to detect in-place overwrites.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use stilra_os::AtomicWrite;

/// Filesystem timestamps tick every few milliseconds; a directory modified
/// within this window of the scan could change again without a new mtime.
const RACY_WINDOW: Duration = Duration::from_millis(100);

/// Indexed names of one font file.
#[derive(Clone)]
pub(super) struct Record {
    /// File identity, size and timestamps; a changed stamp invalidates the record.
    pub stamp: String,
    pub family: String,
    pub style: String,
    /// Legacy family name, which may include the style for non-RIBBI faces.
    pub aliases: String,
}

/// Identity and modification time of one directory, from a single stat.
#[derive(Clone, PartialEq)]
pub(super) struct DirStamp {
    pub path: PathBuf,
    pub device: u64,
    pub inode: u64,
    pub modified: (i64, i64),
}

impl DirStamp {
    pub fn new(path: PathBuf, meta: &fs::Metadata) -> Self {
        Self {
            path,
            device: meta.dev(),
            inode: meta.ino(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        }
    }

    fn is_current(&self) -> bool {
        fs::metadata(&self.path).is_ok_and(|meta| Self::new(self.path.clone(), &meta) == *self)
    }
}

/// Everything one scan learned.
#[derive(Default)]
pub(super) struct Snapshot {
    /// The scanned roots, in search order.
    pub roots: Vec<PathBuf>,
    /// Every directory stat'd, including roots reached twice.
    pub dirs: Vec<DirStamp>,
    pub records: BTreeMap<PathBuf, Record>,
}

impl Snapshot {
    /// The snapshot at `path`; malformed lines are skipped.
    pub fn read(path: &Path) -> Option<Self> {
        let content = fs::read_to_string(path).ok()?;
        let mut snapshot = Self::default();

        for line in content.lines() {
            let fields: Vec<_> = line.split('\t').collect();

            match fields[..] {
                ["R", root] => snapshot.roots.push(root.into()),
                ["D", path, device, inode, seconds, nanoseconds] => {
                    let numbers = (
                        device.parse(),
                        inode.parse(),
                        seconds.parse(),
                        nanoseconds.parse(),
                    );

                    if let (Ok(device), Ok(inode), Ok(seconds), Ok(nanoseconds)) = numbers {
                        snapshot.dirs.push(DirStamp {
                            path: path.into(),
                            device,
                            inode,
                            modified: (seconds, nanoseconds),
                        });
                    }
                }
                ["F", path, stamp, family, style, aliases] => {
                    snapshot.records.insert(
                        path.into(),
                        Record {
                            stamp: stamp.into(),
                            family: family.into(),
                            style: style.into(),
                            aliases: aliases.into(),
                        },
                    );
                }
                _ => {}
            }
        }

        Some(snapshot)
    }

    /// Whether the cached records still describe `roots`: same roots, every
    /// cached directory unchanged, and no missing root has appeared.
    pub fn is_current(&self, roots: &[PathBuf]) -> bool {
        self.roots == roots
            && self.dirs.iter().all(DirStamp::is_current)
            && self.records.iter().all(|(path, record)| {
                path.starts_with("/nix/store")
                    || fs::metadata(path).is_ok_and(|meta| super::file_stamp(&meta) == record.stamp)
            })
            && roots.iter().all(|root| {
                // perf-ok: small bounded `dirs`; linear scan beats building an index
                self.dirs.iter().any(|dir| dir.path == *root) || fs::metadata(root).is_err()
            })
    }

    /// Write atomically through a temporary file. A name that cannot be
    /// stored without ambiguity would silently drop a font on the next warm
    /// start, so such a snapshot writes no cache.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if !self.is_storable() || self.has_racy_directory() {
            return Ok(());
        }

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        // A lost cache only costs a rescan, so skip the fsync.
        AtomicWrite::new(path)
            .without_sync()
            .write_with(|file| self.write_lines(file))
    }

    fn write_lines(&self, file: &mut fs::File) -> io::Result<()> {
        let mut out = io::BufWriter::new(file);

        for root in &self.roots {
            writeln!(out, "R\t{}", root.display())?;
        }

        for dir in &self.dirs {
            writeln!(
                out,
                "D\t{}\t{}\t{}\t{}\t{}",
                dir.path.display(),
                dir.device,
                dir.inode,
                dir.modified.0,
                dir.modified.1,
            )?;
        }

        for (path, record) in &self.records {
            writeln!(
                out,
                "F\t{}\t{}\t{}\t{}\t{}",
                path.display(),
                record.stamp,
                record.family,
                record.style,
                record.aliases,
            )?;
        }

        out.flush()
    }

    /// Whether a directory changed so recently that another change in the
    /// same filesystem timestamp tick would leave its mtime identical.
    fn has_racy_directory(&self) -> bool {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();

        self.dirs.iter().any(|dir| {
            let modified = Duration::new(
                dir.modified.0.max(0) as u64,
                dir.modified.1.clamp(0, 999_999_999) as u32,
            );

            now.saturating_sub(modified) < RACY_WINDOW
        })
    }

    /// Whether every path and name survives the tab-separated format.
    fn is_storable(&self) -> bool {
        let paths = self
            .roots
            .iter()
            .chain(self.dirs.iter().map(|dir| &dir.path))
            .chain(self.records.keys());
        let names = self.records.values().flat_map(|record| {
            [
                &record.stamp,
                &record.family,
                &record.style,
                &record.aliases,
            ]
            .map(String::as_str)
        });

        paths
            .map(|path| path.to_str())
            .chain(names.map(Some))
            .all(|field| field.is_some_and(|field| !field.contains(['\n', '\t', '\r'])))
    }
}
