use std::{
    env,
    ffi::OsStr,
    fs, io,
    os::unix::{
        ffi::OsStrExt,
        fs::{FileExt, PermissionsExt},
    },
    path::{Component, Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use stilra_os::archive::Format;
use stilra_sys::{
    fs::{open_regular, statvfs},
    process_output::ProcessOutput,
};

use crate::fileops::Progress;

// Bound both per-entry bookkeeping and retained path storage before
// building the extraction progress and verification maps.
const MAX_MEMBERS: usize = 100_000;
const MAX_MEMBER_BYTES: usize = 16 << 20;

pub fn probe(path: &Path) -> Option<(Format, crate::fileops::Stamp)> {
    checked(path).map(|(format, stamp, _)| (format, stamp))
}

pub(crate) fn checked(path: &Path) -> Option<(Format, crate::fileops::Stamp, fs::File)> {
    let source = open_regular(path).ok()?;
    let stamp = crate::fileops::Stamp::from(&source.metadata().ok()?);
    let mut bytes = [0; 512];
    let length = source.read_at(&mut bytes, 0).ok()?;

    let format = if length == 0 {
        Format::from_suffix(path)
    } else {
        Format::sniff(&bytes[..length])
    }?;
    Some((format, stamp, source))
}

pub fn executable(program: &OsStr) -> Option<PathBuf> {
    let is_executable = |path: &Path| {
        fs::metadata(path)
            .is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
    };

    let path = Path::new(program);

    if program.as_bytes().contains(&b'/') {
        return is_executable(path).then(|| path.to_owned());
    }

    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|path| is_executable(path))
}

pub(crate) struct Archiver {
    program: PathBuf,
    arguments: Vec<String>,
    unrar: Option<PathBuf>,
    fallback: bool,
}

impl Archiver {
    pub fn new(command: &[String], format: Format) -> io::Result<Self> {
        let (program, arguments) = command.split_first().ok_or_else(missing)?;
        let program = executable(OsStr::new(program)).ok_or_else(missing)?;
        let unrar = (format == Format::Rar)
            .then(|| executable(OsStr::new("unrar")))
            .flatten();

        Ok(Self {
            program,
            arguments: arguments.to_vec(),
            unrar,
            fallback: false,
        })
    }

    pub fn fallback(&mut self, error: &io::Error) -> bool {
        if self.fallback || self.unrar.is_none() || error.kind() != io::ErrorKind::Other {
            return false;
        }

        self.fallback = true;

        true
    }

    pub(super) fn command(&self) -> Command {
        let mut command = if self.fallback {
            Command::new(self.unrar.as_ref().expect("RAR fallback selected"))
        } else {
            let mut command = Command::new(&self.program);
            command.args(&self.arguments);
            command
        };

        command.env("LC_ALL", "C");

        command
    }

    pub fn list(&self, source: &fs::File, output: &ProcessOutput) -> io::Result<Listing> {
        let mut command = self.command();
        let fd = stilra_sys::inherit::descriptor(&mut command, source)?;
        let source = format!("/proc/self/fd/{fd}");

        if self.fallback {
            command.args(["lb", "-p-", "--"]);
        } else {
            command.arg("-tvf");
        }

        command.arg(source);
        let mut listing = Listing {
            sizes_unknown: self.fallback,
            ..Listing::default()
        };

        let mut invalid = false;
        let mut remaining = MAX_MEMBER_BYTES;
        try_run(output, command, |line| {
            let (name, size) = if self.fallback {
                (line, 0)
            } else if let Some(entry) = entry(line) {
                entry
            } else {
                invalid = true;
                return Ok(());
            };

            if listing.entries.len() >= MAX_MEMBERS || name.len() > remaining {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Archive listing exceeds the member count or name size limit",
                ));
            }
            remaining -= name.len();
            let path = Path::new(OsStr::from_bytes(name));

            if !safe_member(path) || (self.fallback && name.contains(&b'\\')) {
                invalid = true;
                return Ok(());
            }

            listing.entries.push((normalized(path), size));
            listing.bytes = listing.bytes.saturating_add(size);
            Ok(())
        })?;

        if invalid {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsafe or unreadable archive listing",
            ));
        }

        Ok(listing)
    }

    pub fn extract(
        &self,
        source: &fs::File,
        staging: &Path,
        listing: Listing,
        progress: &Progress,
    ) -> io::Result<()> {
        let mut command = self.command();
        let fd = stilra_sys::inherit::descriptor(&mut command, source)?;
        let source = format!("/proc/self/fd/{fd}");

        if self.fallback {
            let mut target = staging.as_os_str().to_owned();
            target.push("/");
            command
                .args(["x", "-o-", "-y", "-p-", "--"])
                .arg(source)
                .arg(target);
        } else {
            command
                .args(["-x", "-v", "-f"])
                .arg(source)
                .arg("-C")
                .arg(staging)
                .arg("--no-same-owner");
        }

        // Bound the bytes actually written: listed sizes can lie, and unlisted ones are
        // bounded by the free space instead.
        let limit = (!listing.sizes_unknown).then(|| {
            listing
                .bytes
                .saturating_add(LISTING_SLACK)
                .saturating_add(listing.entries.len() as u64 * 8192)
        });
        let mut tally = super::archiver_progress::Tally::new(listing, progress);
        let finished = AtomicBool::new(false);
        let exceeded = AtomicBool::new(false);

        let result = std::thread::scope(|scope| {
            scope.spawn(|| watch_written(staging, limit, progress, (&finished, &exceeded)));

            let result = run(&progress.child, command, |line| {
                if let Some(name) = line.strip_prefix(b"x ").or_else(|| {
                    self.fallback
                        .then(|| line.strip_prefix(b"Extracting  "))
                        .flatten()
                }) {
                    tally.entry(Path::new(OsStr::from_bytes(name)));
                }
            });
            finished.store(true, Ordering::Relaxed);

            result
        });

        if exceeded.load(Ordering::Relaxed) {
            return Err(io::Error::other("The archive expands past the free space"));
        }

        result?;
        tally.finish();

        Ok(())
    }
}

/// Free space left untouched when the extraction size is unknown.
const FREE_SPACE_RESERVE: u64 = 1 << 30;

/// Bytes written beyond the listed total tolerated for filesystem overhead.
const LISTING_SLACK: u64 = 64 << 20;

/// Cancels the extraction child once it wrote more than `limit` bytes, or, without a
/// limit, all free space beyond the reserve. `flags` is `(finished, exceeded)`.
fn watch_written(
    staging: &Path,
    limit: Option<u64>,
    progress: &Progress,
    flags: (&AtomicBool, &AtomicBool),
) {
    let (finished, exceeded) = flags;

    let Ok(start) = statvfs(staging).map(|space| space.available) else {
        return;
    };

    let allowed = limit.unwrap_or_else(|| start.saturating_sub(FREE_SPACE_RESERVE).max(64 << 20));

    while !finished.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(25));

        if statvfs(staging).is_ok_and(|space| start.saturating_sub(space.available) > allowed) {
            exceeded.store(true, Ordering::Relaxed);
            progress.child.cancel();

            return;
        }
    }
}

#[derive(Default)]
pub(crate) struct Listing {
    pub entries: Vec<(PathBuf, u64)>,
    pub bytes: u64,
    /// The listing could not report real sizes (`unrar lb`), so `bytes` is not a bound.
    pub sizes_unknown: bool,
}

fn entry(line: &[u8]) -> Option<(&[u8], u64)> {
    let mut rest = line;
    let mut fields = [&[][..]; 8];

    for field in &mut fields {
        rest = rest.trim_ascii_start();
        let end = rest.iter().position(u8::is_ascii_whitespace)?;
        *field = &rest[..end];
        rest = &rest[end..];
    }

    let mut name = rest.strip_prefix(b" ")?;

    if fields[0].starts_with(b"l")
        && let Some(split) = name.windows(4).rposition(|part| part == b" -> ")
    {
        name = &name[..split];
    }

    if fields[0].starts_with(b"h")
        && let Some(split) = name.windows(9).rposition(|part| part == b" link to ")
    {
        name = &name[..split];
    }

    Some((name, std::str::from_utf8(fields[4]).ok()?.parse().ok()?))
}

fn safe_member(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

pub(super) fn normalized(path: &Path) -> PathBuf {
    path.components()
        .filter(|part| *part != Component::CurDir)
        .collect()
}

pub(super) fn run(
    output: &ProcessOutput,
    command: Command,
    mut line: impl FnMut(&[u8]),
) -> io::Result<()> {
    try_run(output, command, |bytes| {
        line(bytes);
        Ok(())
    })
}

fn try_run(
    output: &ProcessOutput,
    command: Command,
    mut line: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let mut last = Vec::new();
    let mut encrypted = false;
    let status = output.try_run(command, |bytes| {
        if !bytes.is_empty() {
            last.clear();
            last.extend_from_slice(bytes);
        }

        encrypted |= bytes
            .windows(10)
            .any(|word| word.eq_ignore_ascii_case(b"passphrase"));
        line(bytes)
    })?;

    if encrypted && !status.success() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Encrypted archives are not supported",
        ));
    }

    if !status.success() {
        return Err(io::Error::other(if last.is_empty() {
            format!("Archiver exited with {status}")
        } else {
            String::from_utf8_lossy(&last).into_owned()
        }));
    }

    Ok(())
}

pub(crate) fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "Install libarchive (bsdtar)")
}

#[cfg(test)]
mod tests;
