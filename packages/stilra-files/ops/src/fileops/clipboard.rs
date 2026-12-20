use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{ffi::OsStringExt, fs::MetadataExt},
    path::PathBuf,
    process::Stdio,
    sync::Arc,
};

use super::{Job, Kind};
use stilra_sys::inotify::{DirectoryWatch, WatchId};

const LIMIT: u64 = 16 * 1024 * 1024;
const CHILD_ENV: &str = "STILRA_FILES_CLIPBOARD";

/// A private MIME marker ties an offer to one cut in a shared clipboard file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CutToken {
    scope: u64,
    generation: u128,
}

impl CutToken {
    const PREFIX: &'static str = "application/x-stilra-cut-";
    pub fn mime(self) -> String {
        format!("{}{:x}-{:x}", Self::PREFIX, self.scope, self.generation)
    }
    pub fn parse(mime: &str) -> Option<Self> {
        let (scope, generation) = mime.strip_prefix(Self::PREFIX)?.split_once('-')?;
        Some(Self {
            scope: u64::from_str_radix(scope, 16).ok()?,
            generation: u128::from_str_radix(generation, 16).ok()?,
        })
    }
}

#[derive(Default)]
pub struct Selection {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    pub token: Option<CutToken>,
}

pub enum Request {
    Set(Selection),
    Read,
    CancelCut,
    Paste(PathBuf),
    PasteExternal(PathBuf, Selection),
}

pub struct Updated {
    pub selection: Selection,
    pub paste: Option<Box<Job>>,
}

/// Shared clipboard for windows opened by this process tree. Each worker
/// transaction opens its own file description so the advisory lock serializes
/// writers even when the memfd came from a common parent.
#[derive(Clone)]
pub struct Clipboard(Arc<File>, u64);

impl Clipboard {
    pub fn open() -> io::Result<Self> {
        let file = if std::env::var_os(CHILD_ENV).is_some() {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open("/proc/self/fd/0")?
        } else {
            stilra_sys::memory::anonymous_file()?
        };
        let scope = file.metadata()?.ino();
        Ok(Self(Arc::new(file), scope))
    }

    pub fn new_cut(&self) -> io::Result<CutToken> {
        Ok(CutToken {
            scope: self.1,
            generation: u128::from_ne_bytes(stilra_os::random::bytes()?),
        })
    }

    pub fn watch(&self, watcher: &DirectoryWatch) -> io::Result<WatchId> {
        watcher.watch_writes(self.0.as_ref())
    }

    pub fn share(&self, command: &mut std::process::Command) -> io::Result<()> {
        command
            .stdin(Stdio::from(self.0.try_clone()?))
            .env(CHILD_ENV, "1");
        Ok(())
    }

    pub fn detach(command: &mut std::process::Command) {
        command.stdin(Stdio::null()).env_remove(CHILD_ENV);
    }

    pub fn run(&self, request: Request) -> io::Result<Updated> {
        use std::os::fd::AsRawFd;

        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!("/proc/self/fd/{}", self.0.as_raw_fd()))?;
        file.lock()?;
        let mut selection = read_selection(&mut file, self.1)?;
        let mut paste = None;

        match request {
            Request::Set(value) => {
                write_selection(&file, &value)?;
                selection = value;
            }
            Request::Read => {}
            Request::CancelCut if selection.cut => {
                write_selection(&file, &Selection::default())?;
                selection = Selection::default();
            }
            Request::CancelCut => {}
            Request::Paste(destination) if !selection.paths.is_empty() => {
                let kind = if selection.cut {
                    Kind::Move
                } else {
                    Kind::Copy
                };

                let paths = if selection.cut {
                    write_selection(&file, &Selection::default())?;
                    selection.cut = false;
                    selection.token = None;
                    std::mem::take(&mut selection.paths)
                } else {
                    selection.paths.clone()
                };
                paste = Some(Box::new(Job::new(kind, paths, Some(destination))));
            }
            Request::Paste(_) => {}
            Request::PasteExternal(destination, external) => {
                if external.cut && external.token.is_some_and(|id| id.scope == self.1) {
                    if !selection.cut
                        || external.token != selection.token
                        || external.paths != selection.paths
                    {
                        return Ok(Updated {
                            selection,
                            paste: None,
                        });
                    }
                    selection = Selection::default();
                    write_selection(&file, &selection)?;
                }

                if !external.paths.is_empty() {
                    let kind = if external.cut { Kind::Move } else { Kind::Copy };
                    paste = Some(Box::new(Job::new(kind, external.paths, Some(destination))));
                }
            }
        }

        Ok(Updated { selection, paste })
    }
}

fn read_selection(file: &mut File, scope: u64) -> io::Result<Selection> {
    let mut buffer = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut buffer)?;

    if buffer.len() as u64 > LIMIT {
        return Err(io::Error::other("Clipboard selection is too large"));
    }

    let Some((&tag, paths)) = buffer.split_first() else {
        return Ok(Selection::default());
    };

    let (token, paths) = if tag == 2 {
        let (bytes, paths) = paths
            .split_at_checked(16)
            .ok_or(io::ErrorKind::InvalidData)?;
        let generation = u128::from_le_bytes(bytes.try_into().unwrap());
        (Some(CutToken { scope, generation }), paths)
    } else {
        (None, paths)
    };
    let paths = paths
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(OsString::from_vec(path.to_vec())))
        .filter(|path| path.is_absolute())
        .collect();

    Ok(Selection {
        cut: tag == 1 || tag == 2,
        token,
        paths,
    })
}

fn write_selection(mut file: &File, selection: &Selection) -> io::Result<()> {
    use std::{io::Seek, os::unix::ffi::OsStrExt};

    let size = 1
        + usize::from(selection.token.is_some()) * 16
        + selection
            .paths
            .iter()
            .map(|path| path.as_os_str().len() + 1)
            .sum::<usize>();
    if size as u64 > LIMIT {
        return Err(io::Error::other("Clipboard selection is too large"));
    }

    let mut data = Vec::with_capacity(size);
    if let Some(token) = selection.token {
        data.push(2);
        data.extend_from_slice(&token.generation.to_le_bytes());
    } else {
        data.push(u8::from(selection.cut));
    }

    for path in &selection.paths {
        data.extend_from_slice(path.as_os_str().as_bytes());
        data.push(0);
    }

    file.rewind()?;
    file.write_all(&data)?;

    file.set_len(size as u64)
}

#[cfg(test)]
mod tests;
