//! Moves that say when a folder's permissions could not be put back.
use std::{io, path::Path};

/// [`stilra_os_files::file_tree::relocate`], logging a read-only folder that stayed writable.
pub(super) fn relocate(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(error) = stilra_os_files::file_tree::relocate(source, destination)? {
        stilra_log::warn!(
            "action",
            path = destination,
            "the folder was moved but stays writable: {error}"
        );
    }

    Ok(())
}
