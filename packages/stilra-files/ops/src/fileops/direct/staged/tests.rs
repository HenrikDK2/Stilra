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

/// Records each step, optionally failing one instead of running it.
#[derive(Default)]
struct Recorded {
    order: std::cell::RefCell<Vec<&'static str>>,
    fails: Option<&'static str>,
    /// The destination folder takes files but cannot be read.
    write_only: bool,
    /// The filesystem cannot be flushed at once.
    file_by_file: bool,
}

impl Recorded {
    fn step(&self, name: &'static str, run: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        self.order.borrow_mut().push(name);
        if self.fails == Some(name) {
            return Err(io::Error::other(name));
        }
        run()
    }
}

impl Steps for Recorded {
    type Filesystem = ();

    fn open_folder(&self, folder: &Path) -> io::Result<File> {
        if self.write_only {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Native.open_folder(folder)
    }

    fn open(&self, _: &Path) -> io::Result<Option<()>> {
        self.step("open filesystem", || Ok(()))
            .map(|()| (!self.file_by_file).then_some(()))
    }

    fn sync_copy(&self, (): &()) -> io::Result<()> {
        self.step("sync copy", || Ok(()))
    }

    fn publish(&self, payload: &Path, destination: &Path) -> io::Result<()> {
        self.step("publish", || Native.publish(payload, destination))
    }

    fn sync_folder(&self, folder: &File) -> io::Result<()> {
        self.step("sync folder", || Native.sync_folder(folder))
    }

    fn retire(&self, copies: &[cleanup::Copy], original: &Metadata) -> io::Result<()> {
        self.step("delete source", || Native.retire(copies, original))
    }
}

const ORDER: [&str; 6] = [
    "open filesystem",
    "copy",
    "sync copy",
    "publish",
    "sync folder",
    "delete source",
];

fn recorded_move(fails: Option<&'static str>) -> (Stage, io::Result<Entry>, Recorded) {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-order-").unwrap();
    let source = area.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("file"), b"content").unwrap();
    let steps = Recorded {
        fails,
        ..Recorded::default()
    };
    let cancel = AtomicBool::new(false);
    let destination = area.path().join("destination");
    let result = move_with(&source, &destination, &cancel, &steps, |payload, policy| {
        steps.step("copy", || Ok(()))?;
        copy_tree_with(&source, payload, false, &cancel, &|_| {}, policy)
    });
    (area, result, steps)
}

#[test]
fn a_move_is_durable_before_its_source_is_deleted() {
    let (area, result, steps) = recorded_move(None);
    result.unwrap();
    assert_eq!(*steps.order.borrow(), ORDER);
    assert!(!area.path().join("source").exists());
}

#[test]
fn a_failed_step_stops_the_move_and_keeps_the_source() {
    for (index, step) in ORDER.into_iter().enumerate() {
        let (area, result, steps) = recorded_move(Some(step));
        let error = result.unwrap_err();
        assert!(error.to_string().contains(step), "{error}");
        assert_eq!(*steps.order.borrow(), ORDER[..=index]);

        let kept = |name: &str| fs::read(area.path().join(name).join("file")).ok();
        assert_eq!(kept("source").as_deref(), Some(&b"content"[..]), "{step}");
        // Once published, the copy stays and the error says where.
        let published = index > 3;
        assert_eq!(kept("destination").is_some(), published, "{step}");
        assert_eq!(
            error.get_ref().is_some_and(|inner| inner.is::<Published>()),
            published
        );
        assert_eq!(
            fs::read_dir(area.path()).unwrap().count(),
            1 + usize::from(published),
            "{step}: no staging folder may remain"
        );
    }
}

#[test]
fn a_single_file_and_a_cancelled_flush_keep_the_same_guarantees() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-file-").unwrap();
    let (source, destination) = (area.path().join("source"), area.path().join("destination"));
    let cancel = AtomicBool::new(false);
    fs::write(&source, b"content").unwrap();

    // Its own flush is cheaper than the whole filesystem's.
    let steps = Recorded::default();
    move_with(&source, &destination, &cancel, &steps, |payload, policy| {
        assert!(policy.syncs());
        copy_tree_with(&source, payload, false, &cancel, &|_| {}, policy)
    })
    .unwrap();
    assert_eq!(
        *steps.order.borrow(),
        ["publish", "sync folder", "delete source"]
    );

    // Cancelling while the flush runs must not publish or delete anything.
    let folder = area.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let other = area.path().join("other");
    let steps = Recorded::default();
    let error = move_with(&folder, &other, &cancel, &steps, |payload, policy| {
        let copies = copy_tree_with(&folder, payload, false, &cancel, &|_| {}, policy);
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        copies
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(*steps.order.borrow(), ["open filesystem", "sync copy"]);
    assert!(folder.is_dir() && !other.exists());
}

#[test]
fn a_move_into_a_folder_that_cannot_be_read_is_durable_or_refused() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".staged-drop-box-").unwrap();
    let cancel = AtomicBool::new(false);
    let moved = |name: &str, steps: &Recorded| {
        let source = area.path().join(name);
        let destination = area.path().join(format!("{name}-moved"));
        let result = move_with(&source, &destination, &cancel, steps, |payload, policy| {
            copy_tree_with(&source, payload, false, &cancel, &|_| {}, policy)
        });
        (result, source.exists(), destination.exists())
    };
    let drop_box = |file_by_file| Recorded {
        write_only: true,
        file_by_file,
        ..Recorded::default()
    };
    fs::write(area.path().join("file"), b"content").unwrap();
    fs::create_dir(area.path().join("folder")).unwrap();

    // Without another way to flush the new name, nothing is copied and the source stays.
    let steps = drop_box(true);
    let (result, source, destination) = moved("file", &steps);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert!(source && !destination);

    // The last flush covers the new name, before the source goes.
    let flushed: [(&str, &[&str]); 2] = [
        (
            "file",
            &["open filesystem", "publish", "sync copy", "delete source"],
        ),
        (
            "folder",
            &[
                "open filesystem",
                "sync copy",
                "publish",
                "sync copy",
                "delete source",
            ],
        ),
    ];
    for (name, order) in flushed {
        let steps = drop_box(false);
        let (result, source, destination) = moved(name, &steps);
        result.unwrap();
        assert!(!source && destination, "{name}");
        assert_eq!(*steps.order.borrow(), order, "{name}");
    }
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

        let error = move_with(
            &source,
            &destination,
            &cancel,
            &Native,
            |payload, policy| {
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
            },
        )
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
