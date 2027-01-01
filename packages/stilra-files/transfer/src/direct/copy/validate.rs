use std::{fs::Metadata, io, os::unix::fs::MetadataExt, path::Path};

pub(in super::super) fn same_entry(left: &Metadata, right: &Metadata) -> bool {
    (left.dev(), left.ino()) == (right.dev(), right.ino())
}

pub fn validate_target(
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use std::{fs, sync::atomic::AtomicBool};
    use stilra_os_files::file_tree::Stage;

    #[test]
    fn iterative_copy_handles_deep_directory_tree_without_emfile() {
        let area = Stage::with_prefix(&std::env::temp_dir(), ".copy-deep-").unwrap();
        let source = area.path().join("src");
        let destination = area.path().join("dst");
        let mut cursor = source.clone();
        fs::create_dir(&cursor).unwrap();
        for depth in 0..120 {
            cursor = cursor.join(format!("d{depth}"));
            fs::create_dir(&cursor).unwrap();
        }
        fs::write(cursor.join("leaf.txt"), b"deep").unwrap();

        super::super::copy_tree(
            &source,
            &destination,
            false,
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap();

        let mut check = destination;
        for depth in 0..120 {
            check = check.join(format!("d{depth}"));
        }
        assert_eq!(fs::read(check.join("leaf.txt")).unwrap(), b"deep");
    }
}
