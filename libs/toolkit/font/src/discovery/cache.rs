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
use stilra_os_api::AtomicWrite;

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

    /// From the fields of a stored line.
    fn parse([path, device, inode, seconds, nanoseconds]: [&str; 5]) -> Option<Self> {
        Some(Self {
            path: path.into(),
            device: device.parse().ok()?,
            inode: inode.parse().ok()?,
            modified: (seconds.parse().ok()?, nanoseconds.parse().ok()?),
        })
    }
}

/// Whether the file at `path` is still the one that `stamp` was taken of.
fn is_file_current(path: &Path, stamp: &str) -> bool {
    path.starts_with("/nix/store")
        || fs::metadata(path).is_ok_and(|meta| super::file_stamp(&meta) == stamp)
}

/// Whether `dirs` holds every one of `roots` that exists.
fn covers(dirs: &[DirStamp], roots: &[PathBuf]) -> bool {
    roots.iter().all(|root| {
        // perf-ok: small bounded `dirs`; linear scan beats building an index
        dirs.iter().any(|dir| dir.path == *root) || fs::metadata(root).is_err()
    })
}

/// Everything one scan learned.
#[derive(Default)]
pub(super) struct Snapshot {
    /// An I/O failure left some files or directories unexamined.
    pub incomplete: bool,
    /// The scanned roots, in search order.
    pub roots: Vec<PathBuf>,
    /// Every directory stat'd, including roots reached twice.
    pub dirs: Vec<DirStamp>,
    pub records: BTreeMap<PathBuf, Record>,
    /// Unsupported or unfinished files can become indexable without a directory change.
    pub skipped: BTreeMap<PathBuf, String>,
}

impl Snapshot {
    /// Read a complete snapshot. A malformed record invalidates the entire file.
    pub fn read(path: &Path) -> Option<Self> {
        Self::parse(path, false, |_, _| true)
    }

    pub fn is_current(&self, roots: &[PathBuf]) -> bool {
        self.roots == roots
            && self.dirs.iter().all(DirStamp::is_current)
            && self
                .records
                .iter()
                .all(|(path, record)| is_file_current(path, &record.stamp))
            && self
                .skipped
                .iter()
                .all(|(path, stamp)| is_file_current(path, stamp))
            && covers(&self.dirs, roots)
    }

    /// The snapshot at `path` with only the records that `wanted` takes by family and legacy
    /// family name. `None` unless [`Self::is_current`] holds for all of it.
    pub fn read_current(
        path: &Path,
        roots: &[PathBuf],
        wanted: impl Fn(&str, &str) -> bool,
    ) -> Option<Self> {
        let snapshot = Self::parse(path, true, wanted)?;
        let same = snapshot.roots == roots && snapshot.dirs.iter().all(DirStamp::is_current);
        (same && covers(&snapshot.dirs, roots)).then_some(snapshot)
    }

    fn parse(path: &Path, current: bool, wanted: impl Fn(&str, &str) -> bool) -> Option<Self> {
        let mut content = String::new();
        std::io::Read::read_to_string(&mut stilra_sys::fs::open_regular(path).ok()?, &mut content)
            .ok()?;
        if !content.ends_with('\n') {
            return None;
        }
        let mut snapshot = Self::default();

        for line in content.lines() {
            let mut fields = line.split('\t');
            let mut field = || fields.next();

            match field()? {
                "R" => snapshot.roots.push(field()?.into()),
                "D" => {
                    let dir = DirStamp::parse([field()?, field()?, field()?, field()?, field()?])?;
                    snapshot.dirs.push(dir);
                }
                "S" => {
                    let (path, stamp) = (Path::new(field()?), field()?);
                    if (current && !is_file_current(path, stamp))
                        || snapshot.records.contains_key(path)
                        || snapshot.skipped.insert(path.into(), stamp.into()).is_some()
                    {
                        return None;
                    }
                }
                "F" => {
                    let (path, stamp) = (Path::new(field()?), field()?);
                    let (family, style, aliases) = (field()?, field()?, field()?);

                    if snapshot.skipped.contains_key(path)
                        || (current && !is_file_current(path, stamp))
                    {
                        return None;
                    }

                    if wanted(family, aliases) {
                        let record = Record {
                            stamp: stamp.into(),
                            family: family.into(),
                            style: style.into(),
                            aliases: aliases.into(),
                        };
                        if snapshot.records.insert(path.into(), record).is_some() {
                            return None;
                        }
                    }
                }
                _ => return None,
            }

            if field().is_some() {
                return None;
            }
        }
        Some(snapshot)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if self.incomplete || !self.is_storable() || self.has_racy_directory() {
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

        for (path, stamp) in &self.skipped {
            writeln!(out, "S\t{}\t{stamp}", path.display())?;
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
            .chain(self.skipped.keys())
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
