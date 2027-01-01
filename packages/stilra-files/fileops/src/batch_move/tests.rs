//! Whole jobs that move files between two real filesystems.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use stilra_os_files::file_tree::Stage;

use super::super::{Answer, Engine, Job, Kind, Notice};

/// A folder in memory and one on the temporary filesystem, which are different devices.
fn disks() -> (Stage, Stage) {
    let near = Stage::with_prefix(Path::new("/dev/shm"), ".batch-from-").unwrap();
    let far = Stage::with_prefix(&std::env::temp_dir(), ".batch-to-").unwrap();
    let device = |stage: &Stage| stage.path().metadata().unwrap().dev();
    assert_ne!(device(&near), device(&far));

    (near, far)
}

fn write(folder: &Path, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, name).unwrap();
            path
        })
        .collect()
}

fn listed(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

fn read(folder: &Path, name: &str) -> String {
    fs::read_to_string(folder.join(name)).unwrap()
}

#[test]
fn a_selection_moves_reports_its_progress_and_can_be_undone() {
    let (near, far) = disks();
    let names = ["a", "b", "c", "d"];
    let sources = write(near.path(), &names);
    let mut engine = Engine::default();
    let (job, notice) = engine.run(Job::new(Kind::Move, sources, Some(far.path().into())));

    assert!(matches!(notice, Notice::Done("ok")));
    assert_eq!((job.completed, job.total), (4, 4));
    assert_eq!(job.progress.bytes.load(Ordering::Relaxed), 4);
    assert!(listed(near.path()).is_empty());
    assert_eq!(listed(far.path()), names);
    assert!(names.iter().all(|name| read(far.path(), name) == *name));

    let (_, notice) = engine.run(Job::new(Kind::Undo, Vec::new(), None));
    assert!(matches!(notice, Notice::Done("ok")));
    assert_eq!(listed(near.path()), names);
    assert!(listed(far.path()).is_empty());
}

/// Between plain files sit a folder, a link, an existing name and the same name twice.
#[test]
fn other_items_end_a_batch_and_keep_their_questions() {
    let (near, far) = disks();
    let mut sources = write(
        near.path(),
        &["a", "b", "folder/x", "c", "taken", "d", "other/a", "e"],
    );
    sources[2] = near.path().join("folder");
    std::os::unix::fs::symlink("a", near.path().join("link")).unwrap();
    sources.insert(4, near.path().join("link"));
    fs::write(far.path().join("taken"), b"already here").unwrap();

    let mut engine = Engine::default();
    let mut job = Job::new(Kind::Move, sources, Some(far.path().into()));
    for name in ["taken", "a"] {
        let notice;
        (job, notice) = engine.run(job);
        let Notice::Conflict(details) = notice else {
            panic!("{name} needs an answer");
        };
        assert_eq!(details.destination, far.path().join(name));
        // Everything before the question is finished, not waiting for a flush.
        assert!(job.batch.is_none());
        assert!(!near.path().join("b").exists());
        job.answer(Answer::Skip, None);
    }

    let (job, notice) = engine.run(job);
    assert!(matches!(notice, Notice::Done("ok")));
    assert_eq!(job.completed, job.total);
    assert_eq!(listed(near.path()), ["other", "taken"]);
    assert_eq!(
        listed(far.path()),
        ["a", "b", "c", "d", "e", "folder", "link", "taken"]
    );
    assert_eq!(read(far.path(), "taken"), "already here");
    assert_eq!(read(far.path(), "a"), "a");
    assert_eq!(read(near.path(), "other/a"), "other/a");
}

#[test]
fn a_file_that_cannot_be_copied_stops_the_job_after_the_ones_before_it() {
    let (near, far) = disks();
    let mut sources = write(near.path(), &["a", "b", "c", "d"]);
    // Two links to one file: a move refuses to delete either.
    fs::hard_link(&sources[2], near.path().join("twin")).unwrap();
    sources.insert(3, near.path().join("missing"));

    let mut engine = Engine::default();
    let job = Job::new(Kind::Move, sources, Some(far.path().into()));
    let (job, notice) = engine.run(job);
    assert!(matches!(notice, Notice::Error(_)));
    assert_eq!(listed(far.path()), ["a", "b", "c"]);
    assert_eq!(listed(near.path()), ["d", "twin"]);
    assert_eq!((job.completed, job.remaining()), (3, 2));
}

#[test]
fn cancelling_keeps_every_file_that_is_not_finished() {
    let (near, far) = disks();
    let sources = write(near.path(), &["a", "b", "c"]);
    let mut job = Job::new(Kind::Move, sources, Some(far.path().into()));
    let first = job.pending.pop_front().unwrap();
    assert!(job.batches(&first));
    job.batch_move(&first).unwrap();
    job.progress.cancel.store(true, Ordering::Relaxed);

    let (job, notice) = Engine::default().run(job);
    assert!(matches!(notice, Notice::Done("cancel")));
    assert!(job.batch.is_none());
    assert_eq!(listed(near.path()), ["a", "b", "c"]);
    assert!(listed(far.path()).is_empty(), "no stage may remain");
}

/// Another program takes the last name after the batch looked at it and before its turn.
#[test]
fn a_move_that_can_no_longer_join_finishes_the_ones_before_it() {
    let (near, far) = disks();
    let sources = write(near.path(), &["a", "b"]);
    let mut job = Job::new(Kind::Move, sources, Some(far.path().into()));
    let first = job.pending.pop_front().unwrap();
    assert!(job.batches(&first));
    job.batch_move(&first).unwrap();
    fs::write(far.path().join("b"), b"someone else").unwrap();

    let (mut job, notice) = Engine::default().run(job);
    assert!(matches!(notice, Notice::Conflict(_)));
    assert!(job.batch.is_none());
    assert_eq!(listed(near.path()), ["b"]);

    job.answer(Answer::Skip, None);
    let (job, notice) = Engine::default().run(job);
    assert!(matches!(notice, Notice::Done("ok")));
    assert_eq!(job.completed, job.total);
    assert_eq!(read(far.path(), "a"), "a");
    assert_eq!(read(far.path(), "b"), "someone else");
}

#[test]
fn a_lone_file_and_a_large_one_flush_themselves() {
    let (near, far) = disks();
    let sources = write(near.path(), &["alone", "big", "small"]);
    fs::File::options()
        .write(true)
        .open(&sources[1])
        .unwrap()
        .set_len((8 << 20) + 1)
        .unwrap();

    let far = Some(far.path().to_path_buf());
    for sources in [&sources[..1], &sources[1..], &sources[..2]] {
        let mut job = Job::new(Kind::Move, sources.to_vec(), far.clone());
        let first = job.pending.pop_front().unwrap();
        assert!(!job.batches(&first), "{sources:?}");
    }
}
