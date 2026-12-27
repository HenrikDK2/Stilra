use super::Mode;
use std::{io, path::PathBuf};

#[test]
fn all_opened_paths_must_still_have_the_requested_kind() {
    use std::{fs, os::unix::fs::symlink};
    let stage = stilra_os_files::file_tree::Stage::with_prefix(
        &std::env::temp_dir(),
        ".picker-validation-",
    )
    .unwrap();
    let path = stage.path().join("photo");
    let link = stage.path().join("link");
    symlink(&path, &link).unwrap();
    let paths = [link, path.clone()];
    let check = |mode: Mode| mode.validate_selection(&paths, || false);
    assert!(check(Mode::Multiple).is_err());
    fs::write(&path, []).unwrap();
    assert!(check(Mode::Multiple).is_ok());
    assert!(check(Mode::Directories).is_err());
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(check(Mode::Multiple).is_err());
    assert!(check(Mode::Directories).is_ok());
    assert!(check(Mode::Single).is_err());
    assert_eq!(
        Mode::Directories
            .validate_selection(&paths, || true)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn save_file_allows_a_new_name_but_open_rejects_it() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".picker-save-")
            .unwrap();
    let paths = [stage.path().join("new")];
    assert!(Mode::SaveFile.validate_selection(&paths, || false).is_ok());
    assert!(Mode::Single.validate_selection(&paths, || false).is_err());
}

impl Mode {
    /// Recheck an accepted selection on a filesystem worker. SaveFile can
    /// name a future file, whereas SaveFiles confirms an existing directory.
    pub fn validate_selection(
        self,
        paths: &[PathBuf],
        cancelled: impl Fn() -> bool,
    ) -> io::Result<()> {
        if paths.is_empty() || (!self.multiple_selection() && paths.len() != 1) {
            return Err(io::Error::other("Invalid selection size"));
        }
        for path in paths {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if self == Self::SaveFile {
                continue;
            }
            let metadata = std::fs::metadata(path)?;
            if self.directories_only() {
                if !metadata.is_dir() {
                    return Err(io::ErrorKind::NotADirectory.into());
                }
            } else if !metadata.is_file() {
                return Err(io::Error::other("Selection is no longer a file"));
            }
        }
        Ok(())
    }
}
