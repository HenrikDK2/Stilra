//! Check the public OS re-export using private staging directories.
mod tests {
    use crate::AtomicWrite;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::{fs, path::Path};

    #[test]
    fn an_exact_mode_ignores_what_a_symlink_points_at() {
        let dir = crate::file_tree::Stage::with_prefix(Path::new("/tmp"), ".atomic-").unwrap();
        let target = dir.path().join("target");
        fs::write(&target, "x").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o777)).unwrap();
        let link = dir.path().join("link");
        symlink(&target, &link).unwrap();
        AtomicWrite::new(&link)
            .exact_mode(0o644)
            .write(b"y")
            .unwrap();
        assert_eq!(fs::metadata(&link).unwrap().mode() & 0o777, 0o644);
        assert_eq!(fs::read_to_string(&target).unwrap(), "x");
        // Without it the replacement would have taken the target's mode.
        let other = dir.path().join("other");
        symlink(&target, &other).unwrap();
        AtomicWrite::new(&other).write(b"z").unwrap();
        assert_eq!(fs::metadata(&other).unwrap().mode() & 0o777, 0o777);
    }

    #[test]
    fn legal_long_configuration_name() {
        let scratch =
            crate::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".long-").unwrap();
        for len in [240, 250, 255] {
            let path = scratch.path().join("a".repeat(len));
            fs::write(&path, b"first").unwrap();
            let staged = AtomicWrite::new(&path).prepare(|_| Ok(())).unwrap();
            AtomicWrite::new(&path).write(b"second").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"second");
            drop(staged);
            fs::remove_file(path).unwrap();
            assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn interrupted_trace_cleanup_can_identify_temporary_names() {
        let scratch =
            crate::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".trace-").unwrap();
        let path = scratch.path().join("session.trace");
        let _stage = AtomicWrite::new(&path).prepare(|_| Ok(())).unwrap();
        let mut files = fs::read_dir(scratch.path()).unwrap();
        let name = files.next().unwrap().unwrap().file_name();
        assert!(name.to_string_lossy().starts_with(".session.trace.tmp-"));
        assert!(files.next().is_none());
    }
}
