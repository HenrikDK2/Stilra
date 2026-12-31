use std::{fs, io};

/// Create `directory` and missing parents readable by this user only.
pub fn create_private_dir(directory: &std::path::Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )]

    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn dump_directory_is_private() {
        let root = std::env::temp_dir().join(format!("stilra-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let leaf = root.join("a/b");
        super::create_private_dir(&leaf).unwrap();

        for dir in [&root, &leaf] {
            let mode = std::fs::metadata(dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{}", dir.display());
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
