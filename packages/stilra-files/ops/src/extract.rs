use std::{
    ffi::OsString,
    fs::{self, Permissions},
    io,
    os::unix::fs::PermissionsExt,
    path::{Component, PathBuf},
    sync::atomic::Ordering,
};

use stilra_os::{archive, file_tree::Stage};
use stilra_sys::{fs::statvfs, rename::exclusive};

use crate::{
    archiver::{Archiver, checked},
    extract_verify::Expected,
    fileops::{
        Answer, Item, Job, Kind, Progress, Stamp,
        undo::{Change, Copied},
    },
};

/// Placement policy chosen by the user.
pub enum Placement {
    Here(HereMode),
    Folder(PathBuf),
}

#[derive(Clone, Copy)]
pub enum HereMode {
    Smart,
    Flat,
}

struct Payload {
    stage: Stage,
    destination: PathBuf,
    items: Vec<PathBuf>,
    wrapped: bool,
    complete: bool,
}

impl Job {
    pub fn extract(
        source: PathBuf,
        command: Vec<String>,
        placement: Placement,
        selected: Stamp,
    ) -> Self {
        let mut job = Self::new(Kind::Extract, Vec::new(), None);
        job.extract = Some(Extraction {
            source,
            command,
            placement,
            selected,
            confirmation: None,
        });

        job
    }

    pub fn extract_and_trash(
        source: PathBuf,
        command: Vec<String>,
        mode: HereMode,
        stamp: Stamp,
    ) -> Self {
        let mut job = Self::extract(source.clone(), command, Placement::Here(mode), stamp);
        job.archive_to_trash = Some(Box::new((source, stamp)));
        job
    }

    pub(super) fn prepare_extract(&mut self) -> io::Result<bool> {
        let Some(extract) = self.extract.as_mut() else {
            return Ok(true);
        };

        let Some(payload) = extract.prepare(
            &self.progress,
            self.answer == Some(Answer::Proceed),
            self.archive_to_trash.is_some(),
        )?
        else {
            return Ok(false);
        };

        if self.progress.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }

        if !payload.complete && self.archive_to_trash.take().is_some() {
            self.archive_warning =
                Some("Archive kept because some entries could not be verified".into());
        }

        if payload.wrapped {
            self.changes.extend(payload.publish()?);
        } else {
            self.pending.extend(payload.items.iter().map(|source| {
                Item {
                    destination: Some(
                        payload
                            .destination
                            .join(source.file_name().unwrap_or_default()),
                    ),
                    source: source.clone(),
                    finishing_merge: false,
                    removal: None,
                }
            }));
            self.total = self.pending.len();
            self.stage = Some(payload.stage);
        }

        self.extract = None;
        self.answer = None;

        Ok(true)
    }
}

pub(super) struct Extraction {
    source: PathBuf,
    command: Vec<String>,
    placement: Placement,
    selected: Stamp,
    /// Resume with exactly the extractor presented for consent.
    confirmation: Option<Box<Archiver>>,
}

impl Extraction {
    fn prepare(
        &mut self,
        progress: &Progress,
        approved: bool,
        verify_members: bool,
    ) -> io::Result<Option<Payload>> {
        let (format, stamp, source) =
            checked(&self.source).ok_or_else(|| io::Error::other("Unrecognized archive"))?;
        if self.selected != stamp {
            return Err(io::Error::other("The selected archive has changed"));
        }
        let (mut archiver, mut consent) = if let Some(pending) = self.confirmation.take() {
            (*pending, approved)
        } else {
            (Archiver::new(&self.command, format)?, false)
        };
        let (mut destination, parent, mut wrapped) = self.destination()?;
        let stem = archive::stem(&self.source).to_string_lossy();
        let short_stem: String = stem.chars().take(48).collect();
        let prefix = format!(".{short_stem}.extract-");

        // A switch after extraction failure must go through the same checks
        // as a switch after listing failure. Discard any partial first stage.
        let (stage, mut expected) = loop {
            let listing = match archiver.list(&source, &progress.child) {
                Err(error) if archiver.fallback(&error) => {
                    consent = false;
                    continue;
                }
                result => result?,
            };
            if listing.bytes > statvfs(&parent)?.available {
                return Err(io::Error::other(
                    "Not enough free space to extract the archive",
                ));
            }
            if !consent && needs_confirmation(&listing, stamp.size) {
                self.confirmation = Some(Box::new(archiver));
                return Ok(None);
            }

            let stage = Stage::with_prefix(&parent, &prefix)?;
            let expected = verify_members.then(|| Expected::new(&listing));
            match archiver.extract(&source, stage.path(), listing, progress) {
                Ok(()) => break (stage, expected),
                Err(error) if archiver.fallback(&error) => consent = false,
                Err(error) => return Err(error),
            }
        };

        let items = fs::read_dir(stage.path())?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<_>>>()?;

        if matches!(self.placement, Placement::Here(HereMode::Smart)) {
            wrapped = !(items.len() == 1 && items[0].symlink_metadata()?.is_dir());

            if !wrapped {
                destination = parent;
            }
        }

        let items = crate::extract_verify::verify(
            stage.path(),
            items,
            wrapped,
            progress,
            expected.as_mut(),
        )?;

        Ok(Some(Payload {
            complete: !items.is_empty() && expected.as_ref().is_none_or(Expected::complete),
            stage,
            destination,
            items,
            wrapped,
        }))
    }

    fn destination(&self) -> io::Result<(PathBuf, PathBuf, bool)> {
        let source_folder = self
            .source
            .parent()
            .ok_or_else(|| io::Error::other("Archive has no parent folder"))?;

        match &self.placement {
            Placement::Here(mode) => {
                let folder = source_folder.canonicalize()?;

                let destination = match mode {
                    HereMode::Smart => folder.join(archive::stem(&self.source)),
                    HereMode::Flat => folder.clone(),
                };

                Ok((destination, folder, false))
            }
            Placement::Folder(path) => match path.symlink_metadata() {
                Ok(data) if data.is_dir() => {
                    let folder = path.canonicalize()?;
                    Ok((folder.clone(), folder, false))
                }
                Ok(_) => Err(io::Error::other("Destination must be a folder")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    let parent = path
                        .parent()
                        .ok_or_else(|| io::Error::other("Destination has no parent"))?
                        .canonicalize()?;
                    let Some(Component::Normal(name)) = path.components().next_back() else {
                        return Err(io::Error::other("Invalid folder name"));
                    };

                    Ok((parent.join(name), parent, true))
                }
                Err(error) => Err(error),
            },
        }
    }
}

impl Payload {
    fn publish(self) -> io::Result<Vec<Change>> {
        let mode = fs::read_to_string("/proc/self/status")?
            .lines()
            .find_map(|line| line.strip_prefix("Umask:"))
            .and_then(|mask| u32::from_str_radix(mask.trim(), 8).ok())
            .ok_or_else(|| io::Error::other("Could not read the file creation mask"))?;
        fs::set_permissions(self.stage.path(), Permissions::from_mode(0o777 & !mode))?;
        let name = self.destination.file_name().unwrap_or_default();

        for number in 1..=u32::MAX {
            let mut candidate = OsString::from(name);

            if number > 1 {
                // perf-ok: retried only on a name collision, next to a file-system probe.
                candidate.push(format!(" ({number})"));
            }

            let destination = self.destination.with_file_name(candidate);
            let copied = Copied::new(self.stage.path(), &destination)?;

            match exclusive(self.stage.path(), &destination) {
                Ok(()) => return Ok(vec![Change::Copy(copied)]),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }

        Err(io::Error::other("No available name"))
    }
}

/// Whether the user must confirm: a very large or very expanding archive, or one whose
/// listing could not report sizes at all.
fn needs_confirmation(listing: &crate::archiver::Listing, compressed: u64) -> bool {
    listing.sizes_unknown
        || listing.bytes > 1 << 30 && listing.bytes > compressed.saturating_mul(1000)
}

#[cfg(test)]
#[path = "extract/tests.rs"]
mod tests;
