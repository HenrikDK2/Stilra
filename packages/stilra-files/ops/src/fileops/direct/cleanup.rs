//! Remove only entries that actually made it across a cross-device move.

use std::{
    fs::Metadata,
    io,
    path::{Path, PathBuf},
};

use crate::fileops::Stamp;

mod claim;
pub(super) use claim::remove;

#[derive(Debug)]
pub(in crate::fileops) struct Copy {
    source: PathBuf,
    before: Stamp,
    destination: PathBuf,
    published: Stamp,
}

impl Copy {
    pub(super) fn published_at(&mut self, staged: &Path, destination: &Path) -> io::Result<()> {
        let relative = self
            .destination
            .strip_prefix(staged)
            .map_err(io::Error::other)?;
        let root = relative.as_os_str().is_empty();
        self.destination = if root {
            destination.to_path_buf()
        } else {
            destination.join(relative)
        };

        if root {
            let current = Stamp::from(&self.destination.symlink_metadata()?);
            // Publishing the root changes its ctime, but no other copied state.
            if current
                != (Stamp {
                    changed: current.changed,
                    ..self.published
                })
            {
                return Err(io::Error::other("Destination changed during move"));
            }
            self.published = current;
        }
        Ok(())
    }

    pub(super) fn new(
        source: &Path,
        before: &Metadata,
        destination: &Path,
        output: &Metadata,
    ) -> Self {
        Self {
            source: source.into(),
            before: before.into(),
            destination: destination.into(),
            published: output.into(),
        }
    }

    fn verify_destination(&self) -> io::Result<()> {
        let output = self.destination.symlink_metadata()?;

        if Stamp::from(&output) != self.published {
            return Err(io::Error::other("Destination changed during move"));
        }

        Ok(())
    }

    fn verify(&self, removing: bool) -> io::Result<Metadata> {
        self.verify_destination()?;
        let source = self.source.symlink_metadata()?;
        let current = Stamp::from(&source);

        // Removing children changes their parent directory's timestamps.
        if current.identity != self.before.identity
            || (!(removing && source.is_dir()) && current != self.before)
        {
            return Err(io::Error::other("Source changed during move"));
        }

        Ok(source)
    }
}

pub(super) fn retire(copies: &[Copy], original: &Metadata) -> io::Result<()> {
    // The copy walk records children before their parent. Validate the entire
    // tree before deleting anything, including the root seen before rename.
    if copies
        .last()
        .is_none_or(|root| root.before != Stamp::from(original))
    {
        return Err(io::Error::other("Source changed before copy"));
    }

    // Unlinking one hard link would change the next link's ctime. Refuse
    // before removing anything rather than relaxing the change check.
    let mut identities = std::collections::HashSet::new();

    for entry in copies.iter().rev() {
        entry.verify(false)?;

        if !identities.insert(entry.before.identity) {
            return Err(io::Error::other(
                "Cannot safely move multiple links to the same file",
            ));
        }
    }

    for entry in copies {
        let before = entry.verify(true)?;
        remove(&entry.source, &before, || entry.verify_destination())?;
    }

    Ok(())
}
