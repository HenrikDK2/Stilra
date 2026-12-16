//! Direct, exclusive publication for backends that cannot stage hidden files.

use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, symlink},
    },
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use stilra_os::file_tree;

use super::{checkpoint, cleanup::Copy};

mod policy;
mod rollback;
pub(super) use policy::Policy;
#[cfg(test)]
pub(super) use policy::ignore_unsupported;
pub(super) use rollback::IncompleteRollback;

pub(super) fn same_entry(left: &Metadata, right: &Metadata) -> bool {
    (left.dev(), left.ino()) == (right.dev(), right.ino())
}

pub(super) fn validate_target(
    source: &Path,
    destination: &Path,
    metadata: &Metadata,
    replace: bool,
) -> io::Result<()> {
    if metadata.is_dir() {
        let parent = destination.parent().ok_or(io::ErrorKind::InvalidInput)?;

        if parent.canonicalize()?.starts_with(source.canonicalize()?) {
            return Err(io::Error::other("Cannot put a folder inside itself"));
        }
    }

    if !replace {
        return Ok(());
    }

    let existing = match destination.symlink_metadata() {
        Ok(existing) => existing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };

    if same_entry(metadata, &existing) {
        return Err(io::Error::other("Source and destination are the same item"));
    }

    if existing.is_dir() {
        let parent = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let entry = parent.canonicalize()?.join(name);

        if entry.starts_with(destination.canonicalize()?) {
            return Err(io::Error::other(
                "Cannot replace a folder containing the source",
            ));
        }
    }

    Ok(())
}

pub(super) fn copy_tree(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<Vec<Copy>> {
    copy_tree_with(
        source,
        destination,
        replace,
        cancel,
        advance,
        Policy::direct(),
    )
}

pub(super) fn copy_tree_with(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
    policy: Policy,
) -> io::Result<Vec<Copy>> {
    checkpoint(cancel)?;
    validate_target(source, destination, &source.symlink_metadata()?, replace)?;
    let mut tree = CopyTree {
        cancel,
        advance,
        created: Vec::new(),
        copies: Vec::new(),
        policy,
    };

    let result = tree
        .copy_entry(source, source, destination, replace)
        .and_then(|()| checkpoint(cancel));
    match result {
        Ok(()) => Ok(tree.copies),
        Err(error) => Err(tree.rollback(error)),
    }
}

struct Created {
    path: PathBuf,
    identity: (u64, u64),
}

impl Created {
    fn remove(&self) -> io::Result<()> {
        let metadata = match self.path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };

        if (metadata.dev(), metadata.ino()) != self.identity {
            return Err(io::Error::other("Partial destination was replaced"));
        }

        super::cleanup::remove(&self.path, &metadata, || Ok(()))
    }
}

struct CopyTree<'a, F> {
    cancel: &'a AtomicBool,
    advance: &'a F,
    created: Vec<Created>,
    copies: Vec<Copy>,
    policy: Policy,
}

impl<F: Fn(u64)> CopyTree<'_, F> {
    fn remember(&mut self, path: &Path, metadata: &Metadata) {
        self.created.push(Created {
            path: path.into(),
            identity: (metadata.dev(), metadata.ino()),
        });
    }

    fn rollback(self, error: io::Error) -> io::Error {
        for entry in self.created.iter().rev() {
            if let Err(cleanup) = entry.remove() {
                // A failed claim may retain recovery data inside an ancestor.
                // Leave that tree in place so its reported paths remain usable.
                let root = self.created.first().unwrap_or(entry);
                return io::Error::other(IncompleteRollback::new(
                    error,
                    cleanup,
                    &entry.path,
                    &root.path,
                ));
            }
        }

        error
    }

    fn prepare(&self, destination: &Path, replace: bool) -> io::Result<()> {
        checkpoint(self.cancel)?;

        if replace && file_tree::entry_exists(destination)? {
            file_tree::remove(destination)?;
        }

        Ok(())
    }

    fn copy_entry(
        &mut self,
        source: &Path,
        original: &Path,
        destination: &Path,
        replace: bool,
    ) -> io::Result<()> {
        checkpoint(self.cancel)?;
        let metadata = source.symlink_metadata()?;
        let kind = metadata.file_type();

        let output = if kind.is_symlink() {
            let target = fs::read_link(source)?;
            self.prepare(destination, replace)?;
            symlink(target, destination)?;
            let output = destination.symlink_metadata()?;
            self.remember(destination, &output);
            output
        } else if kind.is_dir() {
            self.copy_directory(source, original, destination, &metadata, replace)?
        } else if kind.is_file() {
            self.copy_file(source, destination, &metadata, replace)?
        } else {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "Special file"));
        };

        if !same_entry(&output, &destination.symlink_metadata()?) {
            return Err(io::Error::other("Destination changed during copy"));
        }

        self.copies
            .push(Copy::new(original, &metadata, destination, &output));

        Ok(())
    }

    fn copy_directory(
        &mut self,
        source: &Path,
        original: &Path,
        destination: &Path,
        metadata: &Metadata,
        replace: bool,
    ) -> io::Result<Metadata> {
        let input = stilra_sys::fs::open_directory(source)?;
        if !same_entry(metadata, &input.metadata()?) {
            return Err(io::Error::other("Source changed during copy"));
        }
        let entries = fs::read_dir(format!("/proc/self/fd/{}", input.as_raw_fd()))?;
        self.prepare(destination, replace)?;
        DirBuilder::new().mode(0o700).create(destination)?;
        let created = destination.symlink_metadata()?;
        self.remember(destination, &created);

        for entry in entries {
            let entry = entry?;
            self.copy_entry(
                &entry.path(),
                &original.join(entry.file_name()),
                &destination.join(entry.file_name()),
                false,
            )?;
        }

        let output = stilra_sys::fs::open_directory(destination)?;

        if !same_entry(&created, &output.metadata()?) {
            return Err(io::Error::other("Destination changed during copy"));
        }

        self.policy.finish(&input, &output, metadata, true)?;
        output.metadata()
    }

    fn copy_file(
        &mut self,
        source: &Path,
        destination: &Path,
        metadata: &Metadata,
        replace: bool,
    ) -> io::Result<Metadata> {
        let mut input = stilra_sys::fs::open_regular(source)?;

        if !same_entry(metadata, &input.metadata()?) {
            return Err(io::Error::other("Source changed during copy"));
        }

        self.prepare(destination, replace)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(destination)?;
        self.remember(destination, &output.metadata()?);

        stream_file(
            &mut input,
            &mut output,
            self.cancel,
            self.advance,
            self.policy.chunk_bytes(),
        )?;
        self.policy.finish(&input, &output, metadata, false)?;
        output.metadata()
    }
}

fn stream_file(
    input: &mut File,
    output: &mut File,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
    chunk_bytes: u64,
) -> io::Result<()> {
    loop {
        checkpoint(cancel)?;
        let copied = io::copy(&mut (&mut *input).take(chunk_bytes), output)?;
        advance(copied);

        if copied == 0 {
            return checkpoint(cancel);
        }
    }
}

#[cfg(test)]
mod tests;
