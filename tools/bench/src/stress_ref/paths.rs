//! Unique output locations stay below the caller's ignored target directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct Paths {
    pub root: PathBuf,
    pub directory: PathBuf,
    pub worktree: PathBuf,
    pub archive: PathBuf,
    pub stamp: String,
    /// The worktree is a reusable build-cache entry: keep it after the run.
    pub cached: bool,
    /// The cached entry already existed and passed validation (not freshly created).
    pub reused: bool,
    slug: String,
}

pub(super) fn slug(reference: &str) -> String {
    let safe: String = reference
        .chars()
        .take(48)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let safe = safe.trim_matches('-');
    if safe.is_empty() {
        "ref".into()
    } else {
        safe.into()
    }
}

/// Do not follow a pre-existing output symlink into another checkout or directory.
fn directory(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(io::Error::other(format!(
            "output path is not a plain directory: {}",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => match fs::create_dir(path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => directory(path),
            result => result,
        },
        Err(error) => Err(error),
    }
}

impl Paths {
    pub fn new(root: &Path, reference: &str) -> io::Result<Self> {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?;
        let stamp = format!("{}-{}", time.as_nanos(), std::process::id());
        let slug = slug(reference);
        let target = root.join(".target");
        directory(&target)?;
        directory(&target.join("stress"))?;
        directory(&target.join("stress-worktrees"))?;
        let mut paths = Self {
            root: root.into(),
            directory: PathBuf::new(),
            worktree: PathBuf::new(),
            archive: PathBuf::new(),
            stamp,
            cached: false,
            reused: false,
            slug,
        };
        paths.name("unresolved");
        fs::create_dir(&paths.directory)?;
        Ok(paths)
    }

    fn name(&mut self, revision: &str) {
        let label = format!("{}-{revision}-{}", self.slug, self.stamp);
        self.directory = self.root.join(".target/stress").join(&label);
        self.archive = self.directory.with_extension("zip");
        self.worktree = self.root.join(".target/stress-worktrees").join(label);
    }

    pub fn pin(&mut self, revision: &str) -> io::Result<()> {
        let short = revision
            .get(..12)
            .ok_or_else(|| io::Error::other("invalid commit ID"))?;
        let old = (
            self.directory.clone(),
            self.worktree.clone(),
            self.archive.clone(),
        );
        self.name(short);
        let renamed = (|| {
            if self.directory.try_exists()? || self.worktree.try_exists()? {
                return Err(io::Error::other("stress output name already exists"));
            }
            fs::rename(&old.0, &self.directory)
        })();
        if renamed.is_err() {
            (self.directory, self.worktree, self.archive) = old;
        }
        renamed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_cannot_form_paths_or_shell_arguments() {
        for reference in ["topic/fast", "../../etc", ";$(id)", "é branch", "--", ""] {
            let label = slug(reference);
            assert!(!label.is_empty() && label.len() <= 48);
            assert!(!label.starts_with('-'));
            assert!(
                label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
            );
            assert_eq!(Path::new(&label).components().count(), 1);
        }
        assert_eq!(slug("origin/topic/fast"), "origin-topic-fast");
        assert_eq!(slug(&"a".repeat(200)).len(), 48);
    }
}
