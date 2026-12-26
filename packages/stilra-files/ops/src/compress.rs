mod encrypted;
mod members;

use std::{
    ffi::OsStr,
    fs, io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
};

use stilra_os_files::{archive::Format, file_tree::Stage, filename::is_single_component};
use stilra_sys::rename;

use crate::{
    archiver::{self, Archiver, Listing},
    archiver_progress::Tally,
    fileops::{Copied, Job, Kind, Progress},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ArchiveFormat {
    #[default]
    Zip,
    Gzip,
    Xz,
    Tar,
}

impl ArchiveFormat {
    pub const ALL: [Self; 4] = [Self::Zip, Self::Gzip, Self::Xz, Self::Tar];

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Gzip => "tar.gz",
            Self::Xz => "tar.xz",
            Self::Tar => "tar",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Zip => "Opens everywhere, including Windows and macOS",
            Self::Gzip => "Fast and common on Linux",
            Self::Xz => "Smallest result, slower to create",
            Self::Tar => "Bundles files without compressing",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.suffix() == value)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    Fast,
    #[default]
    Normal,
    Best,
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Normal, Self::Best];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Normal => "Normal",
            Self::Best => "Best",
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct Levels {
    zip: Option<u8>,
    gzip: Option<u8>,
    xz: Option<u8>,
}

impl Levels {
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let Ok(level @ 0..=9) = value.parse::<u8>() else {
            return false;
        };

        match key {
            "zip" => self.zip = Some(level),
            "gzip" if level > 0 => self.gzip = Some(level),
            "xz" => self.xz = Some(level),
            _ => return false,
        }

        true
    }

    /// Fast and Best override the configured levels; Normal keeps them.
    pub fn with(self, level: Level) -> Self {
        let all = |level| Self {
            zip: Some(level),
            gzip: Some(level),
            xz: Some(level),
        };

        match level {
            Level::Normal => self,
            Level::Fast => all(1),
            Level::Best => all(9),
        }
    }

    fn option(self, format: ArchiveFormat) -> Option<String> {
        let (module, level) = match format {
            ArchiveFormat::Zip => ("zip", self.zip),
            ArchiveFormat::Gzip => ("gzip", self.gzip),
            ArchiveFormat::Xz => ("xz", self.xz),
            ArchiveFormat::Tar => return None,
        };

        Some(format!("{module}:compression-level={}", level?))
    }
}

mod probe;
pub use probe::{free_name_among, measure_sources};

pub fn valid_name(name: &OsStr) -> bool {
    is_single_component(name) && !name.as_bytes().contains(&0)
}

/// Below the fixed passphrase buffer used by bsdtar. Never accept a truncated key.
pub const PASSWORD_BYTES: usize = 255;

/// One archive creation request, with settings captured when it is queued.
pub struct Compression {
    pub sources: Vec<PathBuf>,
    /// Source tree root for relative member paths.
    pub parent: PathBuf,
    /// Folder the archive is written to.
    pub destination: PathBuf,
    pub name: String,
    pub format: ArchiveFormat,
    pub levels: Levels,
    pub archiver: Vec<String>,
    pub config: PathBuf,
    /// Only kept for this job, including explicit retries. Never part of undo history.
    pub password: Option<stilra_sys::secret::SecretInput>,
}

impl Compression {
    pub fn into_job(self) -> Job {
        let mut job = Job::new(Kind::Compress, Vec::new(), None);
        job.total = self.sources.len();
        job.compress = Some(Box::new(self));

        job
    }

    pub(crate) fn run(&self, progress: &Progress) -> io::Result<Copied> {
        self.run_with(progress, encrypted::command)
    }

    /// [`run`](Self::run) with `encryptor` for a ZIP archive with a password.
    fn run_with(
        &self,
        progress: &Progress,
        encryptor: impl FnOnce() -> io::Result<Command>,
    ) -> io::Result<Copied> {
        if self.sources.is_empty() || !valid_name(OsStr::new(&self.name)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Enter an archive name",
            ));
        }
        let members = self.members()?;

        let mut command = if let Some(password) = &self.password {
            if self.format != ArchiveFormat::Zip
                || password.is_empty()
                || password.text().len() > PASSWORD_BYTES
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Invalid ZIP password or format",
                ));
            }
            // Configured archivers may be arbitrary wrappers. Only give the
            // credential to the system bsdtar, with our own argument list.
            encryptor()?
        } else {
            Archiver::new(&self.archiver, Format::Other)?.command()
        };
        let format = self.format.suffix();
        let destination = self.destination.join(format!("{}.{format}", self.name));
        let stage = Stage::beside(&destination)?;
        let staged = stage.path().join(format!(".archive.part.{format}"));
        let listing = self.listing(&members, progress)?;
        let mut tally = Tally::new(listing, progress);
        command.args(["-a", "-c", "-v", "-f"]).arg(&staged);

        let mut options = self
            .levels
            .option(self.format)
            .into_iter()
            .collect::<Vec<_>>();
        if self.password.is_some() {
            options.push("zip:encryption=aes256".to_owned());
        }
        if !options.is_empty() {
            command.arg("--options").arg(options.join(","));
        }

        command.arg("-C").arg(&self.parent);
        members::append(&mut command, &members, progress)?;
        let entry = |line: &[u8]| {
            if let Some(member) = line.strip_prefix(b"a ") {
                tally.entry(Path::new(OsStr::from_bytes(member)));
            }
        };
        if let Some(password) = &self.password {
            let status = progress.child.run_with_secret(command, password, entry)?;
            // Never forward output from a child that handled a credential.
            if !status.success() {
                return Err(io::Error::other(
                    "Could not create an AES-256 encrypted ZIP",
                ));
            }
            encrypted::verify(&staged, progress)?;
        } else {
            archiver::run(&progress.child, command, entry)?;
        }
        tally.finish();

        let archive = self.publish(&staged, &destination, progress)?;

        if let Err(error) =
            stilra_config::edit_file(&self.config, "files", &[("compress-format", format)])
        {
            stilra_log::warn!(
                "app",
                "files: could not remember compression format: {error}"
            );
        }

        Ok(archive)
    }

    fn members(&self) -> io::Result<Vec<PathBuf>> {
        self.sources
            .iter()
            .map(|source| {
                source
                    .strip_prefix(&self.parent)
                    .ok()
                    .filter(|relative| {
                        relative
                            .as_os_str()
                            .as_bytes()
                            .split(|&byte| byte == b'/')
                            .all(|part| valid_name(OsStr::from_bytes(part)))
                    })
                    .map(|name| Path::new(".").join(name))
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidInput, "Invalid archive input")
                    })
            })
            .collect()
    }

    fn listing(&self, members: &[PathBuf], progress: &Progress) -> io::Result<Listing> {
        let mut listing = Listing::default();
        let mut waiting = members.to_vec();

        while let Some(member) = waiting.pop() {
            progress.checkpoint()?;
            let path = self.parent.join(&member);
            let metadata = path.symlink_metadata()?;

            if self.password.is_some() && !(metadata.is_file() || metadata.is_dir()) {
                return Err(io::Error::other(
                    "Encrypted ZIPs can only contain regular files and folders",
                ));
            }
            if metadata.is_dir() {
                for child in fs::read_dir(path)? {
                    progress.checkpoint()?;
                    waiting.push(member.join(child?.file_name()));
                }
            }

            let size = if metadata.is_file() {
                metadata.len()
            } else {
                0
            };
            listing.bytes = listing.bytes.saturating_add(size);
            listing.entries.push((archiver::normalized(&member), size));
        }

        Ok(listing)
    }

    fn publish(
        &self,
        staged: &Path,
        destination: &Path,
        progress: &Progress,
    ) -> io::Result<Copied> {
        let format = self.format.suffix();

        for number in 1..=u32::MAX {
            progress.checkpoint()?;

            let destination = if number == 1 {
                destination.to_owned()
            } else {
                // perf-ok: retried only on a name collision; the join needs an owned path anyway.
                self.destination
                    .join(format!("{} ({number}).{format}", self.name))
            };
            let created = Copied::new(staged, &destination)?;

            match rename::exclusive(staged, &destination) {
                Ok(()) => return Ok(created),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }

        Err(io::Error::other("No available archive name"))
    }
}

#[cfg(test)]
mod tests;
