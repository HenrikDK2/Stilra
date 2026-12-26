//! Recursive native path search. Clients choose the roots, filename policy and result handling.

use std::{
    fs::FileType,
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

mod query;
mod typo;
pub(crate) mod walk;

pub(crate) use query::{Quality, Query, Rank};
pub(crate) use typo::letters;
use walk::Directory;

/// The directory entry's own type. Links are results and are never traversed below a root.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum EntryKind {
    Directory,
    File,
    Link,
    Other,
}

impl From<FileType> for EntryKind {
    fn from(kind: FileType) -> Self {
        if kind.is_dir() {
            Self::Directory
        } else if kind.is_file() {
            Self::File
        } else if kind.is_symlink() {
            Self::Link
        } else {
            Self::Other
        }
    }
}

/// Fold query, basename and parent text alike. Native path bytes never go through this policy.
#[derive(Clone, Copy)]
pub enum Normalization {
    Lowercase,
    Fold(fn(&str) -> String),
}

impl Normalization {
    fn apply(self, text: &str) -> String {
        match self {
            Self::Lowercase => text.to_lowercase(),
            Self::Fold(fold) => fold(text),
        }
    }
}

/// Optional activity tie breaker. Higher counts win, then more recent activity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Activity {
    pub count: u16,
    pub recency: usize,
}

pub struct Policy<'a> {
    pub hidden: bool,
    pub normalization: Normalization,
    pub activity: Option<&'a dyn Fn(&Path) -> Activity>,
}

/// A match ordered by quality, activity, directory preference, depth and native path.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Match {
    rank: Rank,
    pub path: PathBuf,
    pub kind: EntryKind,
}

pub struct Metadata {
    pub size: u64,
    pub modified: Option<i64>,
}

pub enum Event {
    Match(Match, io::Result<Metadata>),
    Unreadable(PathBuf, io::Error),
}

/// Search the supplied roots. Check cancellation between filesystem calls and report unreadable
/// entries while continuing through accessible branches. The receiver can retain and sort matches.
///
/// ```no_run
/// use stilra_desktop_search::path_search::{self, Event, Normalization, Policy};
/// let policy = Policy { hidden: false, normalization: Normalization::Lowercase, activity: None };
/// let mut hits = Vec::new();
/// path_search::scan(["/home/sam/Work".into()], "report", policy, || false, |event| {
///     if let Event::Match(hit, _) = event {
///         hits.push(hit);
///     }
/// })?;
/// hits.sort_unstable();
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn scan(
    roots: impl IntoIterator<Item = PathBuf>,
    text: &str,
    policy: Policy<'_>,
    mut cancelled: impl FnMut() -> bool,
    mut receive: impl FnMut(Event),
) -> io::Result<()> {
    let normalized = policy.normalization.apply(text.trim());
    let query = Query::with_normalization(&normalized, policy.normalization);
    if normalized.is_empty() {
        return Ok(());
    }

    let mut pending: Vec<_> = roots.into_iter().map(Directory::root).collect();
    while let Some(directory) = pending.pop() {
        check(&mut cancelled)?;
        let mut reader = match directory.open().and_then(walk::Reader::open) {
            Ok(reader) => reader,
            Err(error) => {
                receive(Event::Unreadable(directory.path, error));
                continue;
            }
        };

        let included = query.includes_parent(&directory.path);
        let depth = directory.path.components().count();
        loop {
            check(&mut cancelled)?;
            let Some(entry) = reader.next(policy.hidden) else {
                break;
            };

            let (name, kind) = match entry {
                Ok(Some(entry)) => entry,
                Ok(None) => continue,
                Err(error) => {
                    receive(Event::Unreadable(directory.path.clone(), error));
                    continue;
                }
            };

            if kind == EntryKind::Directory {
                pending.push(directory.child(&name, &reader.handle));
            }

            if included {
                let folded = policy.normalization.apply(&name.to_string_lossy());
                if query.could_match(letters(&folded))
                    && let Some(quality) = query.path_name(kind, &folded)
                {
                    let path = directory.path.join(&name);
                    let activity = policy
                        .activity
                        .map_or_else(Activity::default, |get| get(&path));
                    let rank = Rank::new(quality, activity, kind, depth);
                    let metadata = reader.metadata(&name).map(|metadata| Metadata {
                        size: metadata.len(),
                        modified: (metadata.mtime() >= 0).then(|| metadata.mtime()),
                    });
                    receive(Event::Match(Match { rank, path, kind }, metadata));
                }
            }
        }
    }
    Ok(())
}

fn check(cancelled: &mut impl FnMut() -> bool) -> io::Result<()> {
    if cancelled() {
        Err(io::Error::from(io::ErrorKind::Interrupted))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
