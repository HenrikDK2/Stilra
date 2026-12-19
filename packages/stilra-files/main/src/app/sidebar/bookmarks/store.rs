use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

use files_core::bookmarks::{self, Bookmark};
use files_ops::loader::BookmarkResult;
use stilra_os::AtomicWrite;

#[derive(Clone)]
pub(super) enum Edit {
    Add(PathBuf, Option<Anchor>),
    Move(PathBuf, Anchor),
    Rename(PathBuf, String),
    Remove(PathBuf),
    Restore(usize, Bookmark),
}

#[derive(Clone)]
pub(super) struct Anchor {
    pub path: PathBuf,
    pub after: bool,
}

struct Row<'a> {
    raw: &'a str,
    bookmark: Option<Bookmark>,
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

impl Edit {
    pub(super) fn write(self, file: &Path) -> BookmarkResult {
        let parent = file.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Bookmarks file has no parent")
        })?;
        fs::create_dir_all(parent)?;

        // Serialize Files windows through replacement without leaving a lock file.
        let directory = fs::File::open(parent)?;
        directory.lock()?;
        let source = read(file)?;
        let mut rows: Vec<_> = source
            .split_inclusive('\n')
            .map(|raw| Row {
                raw,
                bookmark: bookmarks::parse(raw).pop(),
            })
            .collect();
        let locate = |rows: &[Row<'_>], path: &Path| {
            rows.iter().position(|row| {
                row.bookmark
                    .as_ref()
                    .is_some_and(|item| item.target == path)
            })
        };

        let required = |rows: &[Row<'_>], path: &Path| {
            locate(rows, path).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "Bookmark changed in another window",
                )
            })
        };

        let insert = |rows: &[Row<'_>], anchor: &Anchor| {
            required(rows, &anchor.path).map(|index| index + usize::from(anchor.after))
        };

        let mut removed = None;

        match self {
            Self::Add(path, anchor) => {
                if locate(&rows, &path).is_some() {
                    return Ok(None);
                }

                if !path.is_dir() {
                    return Err(io::Error::new(
                        io::ErrorKind::NotADirectory,
                        "Choose a folder",
                    ));
                }

                let index = anchor
                    .map(|point| insert(&rows, &point))
                    .transpose()?
                    .unwrap_or(rows.len());
                rows.insert(
                    index,
                    Row::new(Bookmark {
                        target: path,
                        label: None,
                    }),
                );
            }
            Self::Move(path, anchor) => {
                if path == anchor.path {
                    return Ok(None);
                }

                let index = required(&rows, &path)?;
                let row = rows.remove(index);
                let dest = insert(&rows, &anchor)?;

                if index == dest {
                    return Ok(None);
                }

                rows.insert(dest, row);
            }
            Self::Rename(path, label) => {
                let index = required(&rows, &path)?;
                let row = &mut rows[index];
                *row = Row::new(Bookmark {
                    target: path,
                    label: (!label.is_empty()).then_some(label),
                });
            }
            Self::Remove(path) => {
                let index = required(&rows, &path)?;
                removed = rows
                    .remove(index)
                    .bookmark
                    .map(|bookmark| (index, bookmark));
            }
            Self::Restore(index, bookmark) => {
                if locate(&rows, &bookmark.target).is_some() {
                    return Ok(None);
                }

                rows.insert(index.min(rows.len()), Row::new(bookmark));
            }
        }

        publish(file, &source, rows)?;

        Ok(removed)
    }
}

fn publish(file: &Path, source: &str, rows: Vec<Row<'_>>) -> io::Result<()> {
    AtomicWrite::new(file).publish(
        |output| {
            for row in rows {
                if row.raw.is_empty() {
                    if let Some(bookmark) = row.bookmark {
                        output.write_all(bookmarks::format(&[bookmark]).as_bytes())?;
                    }
                } else {
                    output.write_all(row.raw.as_bytes())?;

                    if !row.raw.ends_with('\n') {
                        output.write_all(b"\n")?;
                    }
                }
            }

            Ok(())
        },
        |temporary, path| {
            if read(path)? != source {
                return Err(io::Error::other("Bookmarks changed in another window"));
            }

            fs::rename(temporary, path)
        },
    )
}

impl Row<'_> {
    fn new(bookmark: Bookmark) -> Self {
        Self {
            raw: "",
            bookmark: Some(bookmark),
        }
    }
}
