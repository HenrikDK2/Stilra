//! Recursive native path search. Clients choose the roots, filename policy and result handling.

use std::{
    fs::FileType,
    io,
    path::{Path, PathBuf},
};

pub(crate) mod fold;
mod parent;
mod query;
mod typo;
pub(crate) mod walk;
mod words;

pub use fold::fold as fold_text;
pub use query::{DesktopFields, Quality, Query, Rank};
pub use typo::letters;
pub use walk::{DirReader, TreeWalker};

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
    pub(crate) fn apply(self, text: &str) -> String {
        match self {
            Self::Lowercase => text.to_lowercase(),
            Self::Fold(fold) => fold(text),
        }
    }

    pub(crate) fn char_len(self, ch: char) -> usize {
        if ch.is_ascii() {
            return 1;
        }

        match self {
            Self::Lowercase => ch.to_lowercase().map(char::len_utf8).sum(),
            Self::Fold(func) if std::ptr::fn_addr_eq(func, fold::fold as fn(&str) -> String) => {
                fold::folded_char_len(ch)
            }
            Self::Fold(func) => {
                let mut buf = [0_u8; 4];
                func(ch.encode_utf8(&mut buf)).len()
            }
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

/// A match ordered by quality, activity, directory preference, depth, folded length and native path.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Match {
    rank: Rank,
    pub path: PathBuf,
    pub kind: EntryKind,
}

impl Match {
    pub fn new(rank: Rank, path: PathBuf, kind: EntryKind) -> Self {
        Self { rank, path, kind }
    }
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
    let query = Query::with_normalization(text, policy.normalization);
    if query.is_empty() {
        return Ok(());
    }

    let mut walker = TreeWalker::new(roots, policy.hidden);
    while let Some(step) = walker.next_dir() {
        check(&mut cancelled)?;
        let mut dir = match step {
            Ok(dir) => dir,
            Err((path, error)) => {
                receive(Event::Unreadable(path, error));
                continue;
            }
        };

        let included = query.includes_parent_in(dir.path(), dir.root());
        let depth = dir.depth();
        loop {
            check(&mut cancelled)?;
            let Some(entry) = dir.next_entry() else {
                break;
            };

            let (name, kind) = match entry {
                Ok(Some(entry)) => entry,
                Ok(None) => continue,
                Err(error) => {
                    receive(Event::Unreadable(dir.path().to_owned(), error));
                    continue;
                }
            };

            if kind == EntryKind::Directory {
                walker.push_child(&dir, &name);
            }

            if included {
                let folded = policy.normalization.apply(&name.to_string_lossy());
                if query.could_match(letters(&folded))
                    && let Some(quality) = query.path_name(kind, &folded, &name)
                {
                    let path = dir.path().join(&name);
                    let activity = policy
                        .activity
                        .map_or_else(Activity::default, |get| get(&path));
                    let rank = Rank::new(quality, activity, kind, depth, folded.len());
                    let metadata = dir.metadata(&name);
                    receive(Event::Match(Match::new(rank, path, kind), metadata));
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
