//! Publish native cross-device moves atomically, then retire only verified entries.

use std::{io, os::unix::fs::MetadataExt, path::Path, sync::atomic::AtomicBool};
use stilra_os::file_tree::{CopyOptions, Stage};
use stilra_sys::rename::exclusive;

use super::{
    Entry, Published, cleanup,
    copy::{IncompleteRollback, Policy, copy_tree_with},
};

pub(in crate::fileops) fn move_copy(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<Entry> {
    move_with(source, destination, |payload, policy| {
        copy_tree_with(source, payload, false, cancel, advance, policy)
    })
}

fn move_with(
    source: &Path,
    destination: &Path,
    copy: impl FnOnce(&Path, Policy) -> io::Result<Vec<cleanup::Copy>>,
) -> io::Result<Entry> {
    let original = source.symlink_metadata()?;
    let stage = Stage::beside(destination)?;
    let payload = stage.path().join("payload");
    let options = if crate::devices::removable(stage.path().metadata()?.dev()) {
        CopyOptions::default().removable()
    } else {
        CopyOptions::default()
    };
    let mut copies = match copy(&payload, Policy::native(options)) {
        Ok(copies) => copies,
        Err(mut error) => {
            if let Some(incomplete) = error
                .get_mut()
                .and_then(|inner| inner.downcast_mut::<IncompleteRollback>())
            {
                incomplete.recovery_at(stage.preserve());
            }
            return Err(error);
        }
    };
    let moved = payload.symlink_metadata()?;
    exclusive(&payload, destination)?;

    let mut retire = || {
        for copy in &mut copies {
            copy.published_at(&payload, destination)?;
        }
        cleanup::retire(&copies, &original)
    };
    retire()
        .map(|()| Entry::moved(&original, &moved))
        .map_err(|error| io::Error::other(Published(error, destination.into())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn staged_move_publishes_the_complete_tree_and_retires_source() {
        let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-move-").unwrap();
        let source = area.path().join("source");
        let destination = area.path().join("destination");
        fs::create_dir(&source).unwrap();
        fs::create_dir(source.join("folder")).unwrap();
        fs::write(source.join("folder/file"), b"content").unwrap();
        std::os::unix::fs::symlink("folder/file", source.join("link")).unwrap();

        let reported = std::sync::atomic::AtomicU64::new(0);
        move_copy(&source, &destination, &AtomicBool::new(false), &|bytes| {
            reported.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!(
            reported.load(std::sync::atomic::Ordering::Relaxed),
            b"content".len() as u64
        );

        assert!(!source.exists());
        assert_eq!(
            fs::read(destination.join("folder/file")).unwrap(),
            b"content"
        );
        assert_eq!(
            fs::read_link(destination.join("link")).unwrap(),
            Path::new("folder/file")
        );
        assert_eq!(fs::read_dir(area.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejected_publication_preserves_both_existing_entries() {
        let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-conflict-").unwrap();
        let source = area.path().join("source");
        let destination = area.path().join("destination");
        fs::write(&source, b"source").unwrap();
        fs::write(&destination, b"destination").unwrap();

        assert!(move_copy(&source, &destination, &AtomicBool::new(false), &|_| {}).is_err());

        assert_eq!(fs::read(&source).unwrap(), b"source");
        assert_eq!(fs::read(&destination).unwrap(), b"destination");
        assert_eq!(fs::read_dir(area.path()).unwrap().count(), 2);
    }

    #[test]
    fn staged_move_preserves_file_and_symlink_roots() {
        let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-roots-").unwrap();
        let file = area.path().join("file");
        let copied = area.path().join("copied");
        fs::write(&file, b"content").unwrap();
        move_copy(&file, &copied, &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!(fs::read(&copied).unwrap(), b"content");
        assert!(!file.exists());

        let link = area.path().join("link");
        let moved_link = area.path().join("moved-link");
        std::os::unix::fs::symlink("copied", &link).unwrap();
        move_copy(&link, &moved_link, &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!(fs::read_link(moved_link).unwrap(), Path::new("copied"));
        assert!(link.symlink_metadata().is_err());
    }

    #[test]
    fn failed_retirement_preserves_published_copy_and_all_source_links() {
        let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-links-").unwrap();
        let source = area.path().join("source");
        let destination = area.path().join("destination");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("file"), b"content").unwrap();
        fs::hard_link(source.join("file"), source.join("link")).unwrap();

        let error = move_copy(&source, &destination, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(error.get_ref().unwrap().is::<Published>());
        for root in [&source, &destination] {
            for name in ["file", "link"] {
                assert_eq!(fs::read(root.join(name)).unwrap(), b"content");
            }
        }
        assert_eq!(fs::read_dir(area.path()).unwrap().count(), 2);
    }

    #[test]
    fn failed_staged_copy_preserves_only_incomplete_rollback() {
        for retain in [false, true] {
            let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-rollback-").unwrap();
            let source = area.path().join("source");
            let destination = area.path().join("destination");
            fs::create_dir(&source).unwrap();
            fs::write(source.join("file"), b"source").unwrap();
            let cancel = AtomicBool::new(false);
            let mut recovery = None;

            let error = move_with(&source, &destination, |payload, policy| {
                recovery = payload.parent().map(Path::to_path_buf);
                copy_tree_with(
                    &source,
                    payload,
                    false,
                    &cancel,
                    &|bytes| {
                        if bytes == 0 {
                            return;
                        }
                        if retain {
                            fs::write(payload.join("retained"), b"added child").unwrap();
                        }
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    },
                    policy,
                )
            })
            .unwrap_err();

            let recovery = recovery.unwrap();
            assert_eq!(
                error
                    .get_ref()
                    .is_some_and(|inner| inner.is::<IncompleteRollback>()),
                retain
            );
            assert_eq!(fs::read(source.join("file")).unwrap(), b"source");
            assert!(!destination.exists());
            if retain {
                assert!(error.to_string().contains(&recovery.display().to_string()));
                assert_eq!(
                    fs::read(recovery.join("payload/retained")).unwrap(),
                    b"added child"
                );
            } else {
                assert_eq!(error.kind(), io::ErrorKind::Interrupted);
                assert!(!recovery.exists());
            }
        }
    }
}
