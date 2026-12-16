//! Rebase donor Cargo fingerprints onto a worktree: translate dep-info v1 paths and advance a
//! unit's mtime only when every compiler input is byte-identical to the donor's.

use crate::common::repo::normalize;
use std::collections::HashMap;
use std::fs::{self, File, FileTimes};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub type Res<T> = io::Result<T>;

pub fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

pub fn resolve(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn mtime_ns(meta: &fs::Metadata) -> i128 {
    i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec())
}

pub fn ctime_ns(meta: &fs::Metadata) -> i128 {
    i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec())
}

pub fn system_time(ns: i128) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::new((ns / 1_000_000_000) as u64, (ns % 1_000_000_000) as u32)
}

pub fn set_times(path: &Path, accessed: i128, modified: i128) -> Res<()> {
    let times = FileTimes::new()
        .set_accessed(system_time(accessed))
        .set_modified(system_time(modified));

    File::options().write(true).open(path)?.set_times(times)
}

/// Compiler inputs shared by donor and worktree, checked once each.
pub struct Inputs {
    pub primary: PathBuf,
    pub worktree: PathBuf,
    seen: HashMap<PathBuf, (i128, i128)>,
}

impl Inputs {
    pub fn new(primary: &Path, worktree: &Path) -> Inputs {
        Inputs {
            primary: primary.into(),
            worktree: worktree.into(),
            seen: HashMap::new(),
        }
    }

    /// Modification times (donor, local) of a regular, unchanged, identical input file.
    fn matching(&mut self, relative: &Path) -> Res<(i128, i128)> {
        if let Some(found) = self.seen.get(relative) {
            return Ok(*found);
        }

        let donor = self.primary.join(relative);
        let local = self.worktree.join(relative);

        if resolve(&donor) != donor || resolve(&local) != local {
            return Err(bad("symlinked compiler input"));
        }

        let (donor_meta, local_meta) = (fs::metadata(&donor)?, fs::metadata(&local)?);

        if !donor_meta.is_file() || !local_meta.is_file() {
            return Err(bad("nonregular compiler input"));
        }

        if fs::read(&donor)? != fs::read(&local)? {
            return Err(bad("changed compiler input"));
        }

        if ctime_ns(&fs::metadata(&donor)?) != ctime_ns(&donor_meta)
            || ctime_ns(&fs::metadata(&local)?) != ctime_ns(&local_meta)
        {
            return Err(bad("compiler input changed while reading"));
        }

        let times = (mtime_ns(&donor_meta), mtime_ns(&local_meta));
        self.seen.insert(relative.into(), times);

        Ok(times)
    }

    /// Translate Cargo dep-info v1 and advance its mtime only for verified inputs.
    pub fn rebase_dep_info(&mut self, info: &Path, package: &Path) -> Res<()> {
        let original = fs::metadata(info)?;
        let data = fs::read(info)?;
        let header = data.get(..10).ok_or_else(|| bad("short dep-info"))?;

        if header[..6] != [1, 0, 0, 0, 0xff, 1] {
            return Err(bad("unsupported Cargo dep-info"));
        }

        let count = u32::from_le_bytes([header[6], header[7], header[8], header[9]]);

        if count == 0 {
            return Err(bad("workspace unit has no tracked compiler inputs"));
        }

        let mut output = header.to_vec();
        let mut at = 10;
        let mut latest = mtime_ns(&original);

        for _ in 0..count {
            let head = data.get(at..at + 5).ok_or_else(|| bad("short dep-info"))?;
            let kind = head[0];
            let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
            let raw = data
                .get(at + 5..at + 5 + length)
                .ok_or_else(|| bad("short dep-info"))?;

            if data.get(at + 5 + length) != Some(&0) {
                return Err(bad("unsupported Cargo dep-info checksum"));
            }

            at += 6 + length;
            let mut path = PathBuf::from(std::ffi::OsStr::from_bytes(raw));
            let relative = if kind == 0
                && !path.is_absolute()
                && !path.components().any(|c| c.as_os_str() == "..")
            {
                package.join(&path)
            } else if kind == 1 && path.is_absolute() {
                let normalized = normalize(&path);

                if !normalized.starts_with(&self.primary) || resolve(&path) != normalized {
                    return Err(bad("compiler input outside workspace"));
                }

                let relative = normalized
                    .strip_prefix(&self.primary)
                    .map_err(|_| bad("outside"))?
                    .to_path_buf();
                path = self.worktree.join(&relative);
                relative
            } else {
                return Err(bad("compiler input outside workspace"));
            };

            let (donor_time, local_time) = self.matching(&relative)?;

            if donor_time > mtime_ns(&original) {
                return Err(bad("stale donor input"));
            }

            latest = latest.max(local_time);
            let encoded = path.as_os_str().as_bytes();
            output.push(kind);
            output.extend((encoded.len() as u32).to_le_bytes());
            output.extend(encoded);
            output.push(0);
        }

        output.extend(&data[at..]);
        fs::write(info, output)?;

        set_times(
            info,
            i128::from(original.atime()) * 1_000_000_000 + i128::from(original.atime_nsec()),
            latest,
        )
    }
}

/// Child directories of `path`.
pub fn subdirs(path: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| p.is_dir())
        .collect();
    found.sort_unstable();

    found
}

/// Files directly in `directory` whose names satisfy `keep`.
pub fn files_where(directory: &Path, keep: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();

    entries
        .filter(|entry| keep(&entry.file_name().to_string_lossy()))
        .map(|entry| entry.path())
        .collect()
}

/// Fingerprint hashes of the `deps` of a fingerprint JSON, exact (they exceed 2^53).
pub fn dep_hashes(text: &str) -> Option<Vec<u64>> {
    let start = text.find("\"deps\":[")? + "\"deps\":[".len();
    let (mut depth, mut quoted, mut escaped) = (1, false, false);
    let (mut field, mut hashes, mut cell) = (0, Vec::new(), String::new());

    for ch in text[start..].chars() {
        if quoted {
            quoted = !(ch == '"' && !escaped);
            escaped = ch == '\\' && !escaped;
            continue;
        }

        match ch {
            '"' => quoted = true,
            '[' => {
                depth += 1;
                field = 0;
                cell.clear();
            }
            ']' | ',' if depth == 2 => {
                if field == 3 {
                    hashes.push(cell.trim().parse().ok()?);
                }

                field += 1;
                cell.clear();

                if ch == ']' {
                    depth -= 1;
                }
            }
            ']' => {
                depth -= 1;

                if depth == 0 {
                    return Some(hashes);
                }
            }
            _ if depth == 2 => cell.push(ch),
            _ => {}
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dep_hashes_keep_full_u64_precision() {
        let text = concat!(
            r#"{"rustc":1,"deps":[[3,"a",false,18446744073709551615],"#,
            r#"[4,"b, ]",true,7]],"local":[]}"#
        );

        assert_eq!(dep_hashes(text), Some(vec![u64::MAX, 7]));
        assert_eq!(dep_hashes(r#"{"deps":[]}"#), Some(vec![]));
        assert_eq!(dep_hashes("{}"), None);
    }
}
