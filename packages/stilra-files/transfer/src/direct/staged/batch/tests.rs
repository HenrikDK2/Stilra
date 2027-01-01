#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::cell::RefCell;

use super::*;

/// Records each step, optionally failing one instead of running it.
#[derive(Default)]
struct Recorded {
    order: RefCell<Vec<String>>,
    fails: Option<&'static str>,
}

impl Recorded {
    fn step(&self, name: String, run: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let fails = self.fails == Some(name.as_str());
        self.order.borrow_mut().push(name);
        if fails {
            return Err(io::Error::other("failed step"));
        }
        run()
    }
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_str().unwrap().into()
}

impl Steps for &Recorded {
    type Filesystem = ();

    fn open(&self, _: &Path) -> io::Result<Option<()>> {
        Ok(Some(()))
    }

    fn sync_copy(&self, (): &()) -> io::Result<()> {
        self.step("flush".into(), || Ok(()))
    }

    fn publish(&self, payload: &Path, destination: &Path) -> io::Result<()> {
        self.step(format!("publish {}", name(destination)), || {
            Native.publish(payload, destination)
        })
    }

    fn sync_folder(&self, folder: &File) -> io::Result<()> {
        self.step("flush folder".into(), || Native.sync_folder(folder))
    }

    fn retire(&self, copies: &[cleanup::Copy], original: &Metadata) -> io::Result<()> {
        self.step(format!("delete {}", original.len()), || {
            Native.retire(copies, original)
        })
    }
}

const NAMES: [&str; 3] = ["a", "b", "c"];
const ORDER: [&str; 8] = [
    "flush",
    "publish a",
    "publish b",
    "publish c",
    "flush folder",
    "delete 1",
    "delete 2",
    "delete 3",
];

/// Three files, one, two and three bytes long, copied into a batch.
fn batch<'a>(steps: &'a Recorded, cancel: &AtomicBool) -> (Stage, Batch<&'a Recorded>) {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".batch-").unwrap();
    let (from, to) = (area.path().join("from"), area.path().join("to"));
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    let mut batch = Batch::open_with(steps, &to).unwrap();

    for (index, name) in NAMES.into_iter().enumerate() {
        fs::write(from.join(name), vec![b'x'; index + 1]).unwrap();
        batch
            .add(&from.join(name), &to.join(name), cancel, &|_| {})
            .unwrap();
    }

    (area, batch)
}

fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| name(&entry.unwrap().path()))
        .collect();
    names.sort_unstable();
    names
}

fn names(pairs: &[Pair]) -> Vec<String> {
    pairs.iter().map(|(source, _)| name(source)).collect()
}

#[test]
fn a_batch_flushes_twice_and_deletes_sources_last() {
    let steps = Recorded::default();
    let cancel = AtomicBool::new(false);
    let (area, batch) = batch(&steps, &cancel);
    let (from, to) = (area.path().join("from"), area.path().join("to"));
    // Nothing is flushed, published or deleted while copying; stages are hidden folders.
    assert!(steps.order.borrow().is_empty());
    assert_eq!(files(&from), NAMES);
    assert!(files(&to).iter().all(|name| name.starts_with('.')));

    let settled = batch.settle(&cancel).unwrap();
    assert_eq!(*steps.order.borrow(), ORDER);
    assert_eq!(settled.moved.len(), 3);
    assert!(settled.returned.is_empty() && settled.failed.is_empty());
    assert!(files(&from).is_empty());
    assert_eq!(files(&to), NAMES, "no stage may remain");
}

#[test]
fn a_failed_step_never_costs_a_source_without_a_durable_copy() {
    for (index, step) in ORDER.into_iter().enumerate() {
        let steps = Recorded {
            fails: Some(step),
            ..Recorded::default()
        };
        let cancel = AtomicBool::new(false);
        let (area, batch) = batch(&steps, &cancel);
        let settled = batch.settle(&cancel).unwrap();
        let (from, to) = (
            files(&area.path().join("from")),
            files(&area.path().join("to")),
        );
        let order = steps.order.borrow();
        let failed: Vec<_> = settled
            .failed
            .iter()
            .map(|(pair, _)| pair.clone())
            .collect();

        // Every file is in at least one place, and one that did not move keeps its source.
        for name in NAMES {
            let moved = settled.moved.iter().any(|(pair, _)| pair.0.ends_with(name));
            assert!(from.contains(&name.to_owned()) != moved, "{step}: {name}");
            assert!(!moved || to.contains(&name.to_owned()), "{step}: {name}");
        }
        assert!(to.iter().all(|name| !name.starts_with('.')), "{step}");

        match index {
            0 => {
                assert_eq!(*order, ["flush"], "nothing is published unflushed");
                assert_eq!(names(&settled.returned), NAMES);
            }
            1..=3 => {
                assert_eq!(names(&settled.returned), [NAMES[index - 1]], "{step}");
                assert_eq!(settled.moved.len(), 2, "{step}");
            }
            4 => {
                assert_eq!(names(&failed), NAMES);
                assert!(!order.iter().any(|step| step.starts_with("delete")));
            }
            _ => {
                assert_eq!(names(&failed), [NAMES[index - 5]], "{step}");
                assert_eq!(settled.moved.len(), 2, "{step}");
            }
        }
        assert!(
            settled
                .failed
                .iter()
                .all(|(_, error)| error.get_ref().is_some_and(|inner| inner.is::<Published>()))
        );
    }
}

#[test]
fn cancelling_or_dropping_a_batch_leaves_only_the_sources() {
    let steps = Recorded::default();
    for settle in [false, true] {
        let cancel = AtomicBool::new(false);
        let (area, batch) = batch(&steps, &cancel);
        if settle {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            let error = batch.settle(&cancel).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        } else {
            drop(batch);
        }
        assert_eq!(files(&area.path().join("from")), NAMES);
        assert!(files(&area.path().join("to")).is_empty());
    }
}

#[test]
fn a_name_or_source_that_changes_before_the_flush_is_left_alone() {
    let steps = Recorded::default();
    let cancel = AtomicBool::new(false);
    let (area, batch) = batch(&steps, &cancel);
    let (from, to) = (area.path().join("from"), area.path().join("to"));
    fs::write(to.join("a"), b"someone else").unwrap();
    fs::write(from.join("b"), b"edited meanwhile").unwrap();

    let settled = batch.settle(&cancel).unwrap();
    assert_eq!(names(&settled.returned), ["a"]);
    assert_eq!(fs::read(to.join("a")).unwrap(), b"someone else");
    assert_eq!(settled.failed.len(), 1);
    assert_eq!(fs::read(from.join("b")).unwrap(), b"edited meanwhile");
    assert_eq!(files(&from), ["a", "b"]);
    assert_eq!(files(&to), NAMES);
}
