//! Exclusive renames that also accept folders without write permission.

use std::{
    fs::Permissions,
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
pub fn relocate(source: &Path, destination: &Path) -> io::Result<()> {
    let denied = match stilra_sys::rename::exclusive(source, destination) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => error,
        result => return result,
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
    let restored = folder.set_permissions(Permissions::from_mode(mode));
    moved?;

    // An error tells the caller that nothing moved, so make that true. A folder that
    // cannot go back has moved, and callers must record where it is.
    if let Err(error) = restored
        && stilra_sys::rename::exclusive(destination, source).is_ok()
    {
        return Err(error);
    }

    Ok(())
}
