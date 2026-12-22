//! Exclusive renames that also accept folders without write permission.

use std::{
    fs::{File, Permissions},
    io,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

const OWNER_WRITE: u32 = 0o200;

/// Move an entry without replacing anything at `destination`.
///
/// Moving a folder to another parent updates its `..`, so the kernel requires write
/// permission on the folder itself. Grant it to the owner for the rename only: a
/// complete copy or a trashed folder keeps the permissions it was given.
///
/// An error means that nothing moved. `Some` is why a moved folder stayed writable.
pub fn relocate(source: &Path, destination: &Path) -> io::Result<Option<io::Error>> {
    relocate_with(source, destination, File::set_permissions)
}

fn relocate_with(
    source: &Path,
    destination: &Path,
    restore: impl FnOnce(&File, Permissions) -> io::Result<()>,
) -> io::Result<Option<io::Error>> {
    let denied = match stilra_sys::rename::exclusive(source, destination) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => error,
        result => return result.map(|()| None),
    };
    // The descriptor follows the folder through the rename. Anything that is not a
    // read-only folder was refused for another reason.
    let Ok(folder) = stilra_sys::fs::open_directory(source) else {
        return Err(denied);
    };
    let mode = folder.metadata()?.mode() & 0o7777;

    if mode & OWNER_WRITE != 0
        || folder
            .set_permissions(Permissions::from_mode(mode | OWNER_WRITE))
            .is_err()
    {
        return Err(denied);
    }

    let moved = stilra_sys::rename::exclusive(source, destination);
    let restored = restore(&folder, Permissions::from_mode(mode));
    moved?;

    let Err(error) = restored else {
        return Ok(None);
    };

    // An error tells the caller that nothing moved, so make that true. A folder that
    // cannot go back has moved, and callers must record where it is.
    match stilra_sys::rename::exclusive(destination, source) {
        Ok(()) => Err(error),
        Err(_) => Ok(Some(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::Stage;
    use super::*;

    #[test]
    fn permissions_that_cannot_be_restored_undo_the_move_or_are_reported() {
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".stilra-relocate-").unwrap();
        let [source, target] = ["from", "to"].map(|name| {
            let parent = stage.path().join(name);
            std::fs::create_dir(&parent).unwrap();
            parent.join("folder")
        });
        std::fs::create_dir(&source).unwrap();
        let lock = || {
            std::fs::set_permissions(&source, Permissions::from_mode(0o500)).unwrap();
        };
        let refused = || io::Error::other("refused");
        lock();

        if stilra_sys::rename::exclusive(&source, &target).is_ok() {
            eprintln!("skipped: this user may move read-only folders");
            return;
        }

        let error = relocate_with(&source, &target, |_, _| Err(refused())).unwrap_err();
        assert_eq!(error.to_string(), "refused");
        assert!(source.is_dir() && !target.exists());

        // Something took the old place meanwhile: the folder stays where it went.
        lock();
        let left = relocate_with(&source, &target, |_, _| {
            std::fs::create_dir(&source).unwrap();
            Err(refused())
        });
        assert_eq!(left.unwrap().unwrap().to_string(), "refused");
        assert!(target.is_dir());
    }
}
