//! The order of the steps that keep one durable copy at every moment.
use super::*;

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
