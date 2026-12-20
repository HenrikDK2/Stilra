//! Native Files selection requests. The caller owns its window and consumes the result.

use std::{
    ffi::{OsStr, OsString},
    io::{self, Read, Write},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub mod portal;
mod validate;

/// Directory confirmation intent, for example `DirectoryAction::SaveHere`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectoryAction {
    SelectFolder,
    SaveHere,
}

/// Selection policy. Use `Mode::Single` to accept one file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Single,
    Multiple,
    Directories,
    SaveFile,
    Directory(DirectoryAction),
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "Select File",
            Self::Multiple => "Select Files",
            Self::Directories => "Select Folders",
            Self::SaveFile => "Save",
            Self::Directory(DirectoryAction::SelectFolder) => "Select Folder",
            Self::Directory(DirectoryAction::SaveHere) => "Save here",
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Multiple => "multiple",
            Self::Directories => "directories",
            Self::SaveFile => "save-file",
            Self::Directory(DirectoryAction::SelectFolder) => "directory",
            Self::Directory(DirectoryAction::SaveHere) => "save-here",
        }
    }

    pub fn multiple_selection(self) -> bool {
        matches!(self, Self::Multiple | Self::Directories)
    }

    pub fn directories_only(self) -> bool {
        matches!(self, Self::Directory(_) | Self::Directories)
    }
}

/// A named group of filename extensions, such as `FileType::new("JPEG", ["jpg", "jpeg"])`.
#[derive(Debug)]
pub struct FileType {
    pub label: String,
    extensions: Vec<String>,
    patterns: Vec<String>,
    mimes: Vec<String>,
}

impl FileType {
    pub fn new(
        label: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            label: label.into(),
            extensions: extensions.into_iter().map(Into::into).collect(),
            patterns: Vec::new(),
            mimes: Vec::new(),
        }
    }

    pub fn patterns(mut self, patterns: Vec<String>) -> Self {
        self.patterns = patterns;
        self
    }

    pub fn mimes(mut self, mimes: Vec<String>) -> Self {
        self.mimes = mimes;
        self
    }

    pub fn uses_mime(&self) -> bool {
        !self.mimes.is_empty()
    }

    pub fn accepts(&self, path: &Path, mime: Option<&str>) -> bool {
        let name = path.file_name();
        self.mimes.iter().any(|allowed| {
            mime.is_some_and(|mime| {
                allowed == mime
                    || allowed
                        .strip_suffix('*')
                        .is_some_and(|prefix| mime.starts_with(prefix))
            })
        }) || self
            .patterns
            .iter()
            .any(|pattern| name.is_some_and(|name| stilra_sys::fs::filename_matches(pattern, name)))
            || path
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|extension| {
                    self.extensions
                        .iter()
                        .any(|allowed| extension.eq_ignore_ascii_case(allowed))
                })
    }
}

/// Request Files to select a path.
///
/// ```no_run
/// use stilra_desktop::file_picker::{DirectoryAction, PickerRequest};
/// let request = PickerRequest::directory("/tmp", DirectoryAction::SaveHere);
/// let pending = request.spawn()?;
/// let result = pending.wait()?;
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Debug)]
pub struct PickerRequest {
    pub initial: PathBuf,
    pub mode: Mode,
    pub types: Vec<FileType>,
    pub name: OsString,
    pub filter: usize,
}

impl PickerRequest {
    pub const COMMAND: &str = "--picker-v1";

    pub fn files(initial: impl Into<PathBuf>, types: Vec<FileType>) -> Self {
        Self {
            initial: initial.into(),
            mode: Mode::Single,
            types,
            name: OsString::new(),
            filter: 0,
        }
    }

    pub fn multiple(mut self) -> Self {
        self.mode = Mode::Multiple;
        self
    }

    pub fn directory(initial: impl Into<PathBuf>, action: DirectoryAction) -> Self {
        Self {
            initial: initial.into(),
            mode: Mode::Directory(action),
            types: Vec::new(),
            name: OsString::new(),
            filter: 0,
        }
    }

    pub fn spawn(&self) -> io::Result<PendingPicker> {
        let files = crate::executable("stilra-files")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Files is unavailable"))?;
        self.spawn_with(&files)
    }

    pub fn spawn_with(&self, executable: &Path) -> io::Result<PendingPicker> {
        self.spawn_inner(executable, false)
    }

    fn spawn_inner(&self, executable: &Path, portal: bool) -> io::Result<PendingPicker> {
        let mut command = Command::new(executable);
        command.env_remove(portal::REPLY_ENV);

        if portal {
            command.env(portal::REPLY_ENV, "1");
        }

        command
            .args([Self::COMMAND, self.mode.argument()])
            .arg(&self.initial)
            .arg(&self.name)
            .arg(self.filter.to_string());
        for kind in &self.types {
            command.arg(&kind.label);

            for rules in [&kind.extensions, &kind.patterns, &kind.mimes] {
                command.arg(rules.len().to_string()).args(rules);
            }
        }

        let (reader, writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        command.stdin(Stdio::null()).stdout(OwnedFd::from(writer));

        Ok(PendingPicker {
            child: Some(command.spawn()?),
            reader,
            buffer: Vec::new(),
            filter: None,
            portal,
        })
    }

    pub fn parse(mut arguments: impl Iterator<Item = OsString>) -> io::Result<Self> {
        let invalid =
            || io::Error::new(io::ErrorKind::InvalidInput, "Invalid Files picker request");
        let mode = match arguments.next().as_deref().and_then(OsStr::to_str) {
            Some("single") => Mode::Single,
            Some("multiple") => Mode::Multiple,
            Some("directories") => Mode::Directories,
            Some("save-file") => Mode::SaveFile,
            Some("directory") => Mode::Directory(DirectoryAction::SelectFolder),
            Some("save-here") => Mode::Directory(DirectoryAction::SaveHere),
            _ => return Err(invalid()),
        };

        let initial = PathBuf::from(arguments.next().ok_or_else(invalid)?);
        let name = arguments.next().ok_or_else(invalid)?;
        let filter = arguments
            .next()
            .and_then(|value| value.to_str()?.parse().ok())
            .ok_or_else(invalid)?;
        let mut types = Vec::new();

        while let Some(label) = arguments.next() {
            let label = label.into_string().map_err(|_| invalid())?;
            let mut rules = || -> io::Result<Vec<String>> {
                let count = arguments
                    .next()
                    .and_then(|value| value.to_str()?.parse::<u16>().ok())
                    .ok_or_else(invalid)?;
                (0..count)
                    .map(|_| {
                        arguments
                            .next()
                            .and_then(|value| value.into_string().ok())
                            .ok_or_else(invalid)
                    })
                    .collect()
            };

            types.push(
                FileType::new(label, rules()?)
                    .patterns(rules()?)
                    .mimes(rules()?),
            );
        }

        Ok(Self {
            initial,
            mode,
            types,
            name,
            filter,
        })
    }

    pub fn reply(paths: &[PathBuf], mut output: impl Write) -> io::Result<()> {
        for path in paths {
            output.write_all(path.as_os_str().as_bytes())?;
            output.write_all(&[0])?;
        }

        output.flush()
    }
}

/// A running picker returned by `PickerRequest::spawn`. Wait on a background lane.
pub struct PendingPicker {
    child: Option<Child>,
    reader: UnixStream,
    buffer: Vec<u8>,
    filter: Option<usize>,
    portal: bool,
}

impl AsFd for PendingPicker {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.reader.as_fd()
    }
}

impl Drop for PendingPicker {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Accepted paths or cancellation, matched as `PickerOutcome::Selected(paths)` or
/// `PickerOutcome::Cancelled`.
#[derive(Debug, Eq, PartialEq)]
pub enum PickerOutcome {
    Selected(Vec<PathBuf>),
    Cancelled,
}

impl PendingPicker {
    pub fn wait(mut self) -> io::Result<PickerOutcome> {
        self.reader.set_nonblocking(false)?;
        self.reader.read_to_end(&mut self.buffer)?;

        self.finish()
    }

    pub fn read_ready(&mut self) -> io::Result<Option<PickerOutcome>> {
        match self.reader.read_to_end(&mut self.buffer) {
            Ok(_) => self.finish().map(Some),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn finish(&mut self) -> io::Result<PickerOutcome> {
        let status = self.child.take().ok_or(io::ErrorKind::BrokenPipe)?.wait()?;

        if !status.success() {
            return Err(io::Error::other(format!(
                "Files picker exited with {status}",
            )));
        }

        if self.buffer.is_empty() {
            return Ok(PickerOutcome::Cancelled);
        }

        let paths = self.buffer.strip_suffix(&[0]).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Incomplete Files picker result")
        })?;

        let mut paths = paths.split(|byte| *byte == 0);

        if self.portal {
            self.filter = paths
                .next_back()
                .and_then(|field| str::from_utf8(field).ok()?.parse().ok());
        }

        Ok(PickerOutcome::Selected(
            paths
                .map(|path| PathBuf::from(OsString::from_vec(path.to_vec())))
                .collect(),
        ))
    }
}
