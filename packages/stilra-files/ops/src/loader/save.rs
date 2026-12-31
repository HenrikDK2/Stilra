use std::{io, path::Path};

/// Only a missing leaf in an existing directory is a new file.
pub(super) fn existing_file(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(info) => {
            let target = if info.is_symlink() {
                path.metadata()?
            } else {
                info
            };

            if target.is_file() {
                Ok(true)
            } else {
                Err(io::Error::other(
                    "Choose a regular file, not a folder or device",
                ))
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let parent = path.parent().ok_or(error)?;
            if parent.metadata()?.is_dir() {
                Ok(false)
            } else {
                Err(io::ErrorKind::NotADirectory.into())
            }
        }
        Err(error) => Err(error),
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn save_distinguishes_new_files_from_invalid_destinations() {
    use std::{fs, os::unix::fs::symlink};
    let dir =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".save-").unwrap();
    let path = dir.path().join("file");
    assert!(!existing_file(&path).unwrap());
    assert!(existing_file(&path.join("child")).is_err());
    assert!(existing_file(dir.path()).is_err());
    let link = dir.path().join("link");
    symlink(&path, &link).unwrap();
    assert!(existing_file(&link).is_err());
    fs::write(&path, "content").unwrap();
    assert!(existing_file(&link).unwrap());
    assert!(existing_file(&path).unwrap());
}
