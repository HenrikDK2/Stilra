use std::{
    env,
    ffi::OsStr,
    fs,
    io::{self, Read},
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Component, Path, PathBuf},
    process::Command,
};

use stilra_os::archive::Format;
use stilra_sys::{fs::open_regular, process_output::ProcessOutput};

use crate::fileops::Progress;

pub fn probe(path: &Path) -> Option<Format> {
    let source = open_regular(path).ok()?;
    let mut bytes = [0; 512];
    let length = source.take(512).read(&mut bytes).ok()?;

    if length == 0 {
        Format::from_suffix(path)
    } else {
        Format::sniff(&bytes[..length])
    }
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

    pub fn list(&self, source: &Path, output: &ProcessOutput) -> io::Result<Listing> {
        let mut command = self.command();

        if self.fallback {
            command.args(["lb", "-p-", "--"]);
        } else {
            command.arg("-tvf");
        }

        command.arg(source);
        let mut listing = Listing::default();
        let mut invalid = false;
        run(output, command, |line| {
            let (name, size) = if self.fallback {
                (line, 0)
            } else if let Some(entry) = entry(line) {
                entry
            } else {
                invalid = true;
                return;
            };

            let path = Path::new(OsStr::from_bytes(name));

            if !safe_member(path) || (self.fallback && name.contains(&b'\\')) {
                invalid = true;
                return;
            }

            listing.entries.push((normalized(path), size));
            listing.bytes = listing.bytes.saturating_add(size);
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
        source: &Path,
        staging: &Path,
        listing: Listing,
        progress: &Progress,
    ) -> io::Result<()> {
        let mut command = self.command();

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

        let mut tally = super::archiver_progress::Tally::new(listing, progress);
        run(&progress.child, command, |line| {
            if let Some(name) = line.strip_prefix(b"x ").or_else(|| {
                self.fallback
                    .then(|| line.strip_prefix(b"Extracting  "))
                    .flatten()
            }) {
                tally.entry(Path::new(OsStr::from_bytes(name)));
            }
        })?;
        tally.finish();

        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Listing {
    pub entries: Vec<(PathBuf, u64)>,
    pub bytes: u64,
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
    let mut last = Vec::new();
    let mut encrypted = false;
    let status = output.run(command, |bytes| {
        if !bytes.is_empty() {
            last.clear();
            last.extend_from_slice(bytes);
        }

        encrypted |= bytes
            .windows(10)
            .any(|word| word.eq_ignore_ascii_case(b"passphrase"));
        line(bytes);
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
