#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::fs;

use stilra_os_files::file_tree::Stage;

use super::{
    super::{
        Answer, Engine, Job, Kind, Notice, Progress, batch_cache::BatchCache, sharing::Sharing,
    },
    Conflict, Transfer,
};

#[test]
fn replace_all_never_auto_trashes_existing_directory_on_file_vs_dir_collision() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-h47-").unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("victim")).unwrap();

    fs::write(src.join("a.txt"), "new-a").unwrap();
    fs::write(src.join("victim"), "incoming-file").unwrap();
    fs::write(dst.join("a.txt"), "old-a").unwrap();
    fs::write(dst.join("victim/important.txt"), "do-not-trash").unwrap();

    // Direct Transfer::run with file-level Replace All cached must ask, never replace/trash.
    let progress = Progress::default();
    let mut cache = BatchCache::default();
    let mut sharing = Sharing::default();
    let src_victim = src.join("victim");
    let dst_victim = dst.join("victim");
    let transfer = Transfer::new(
        Kind::Copy,
        &src_victim,
        &dst_victim,
        &progress,
        &mut cache,
        &mut sharing,
    )
    .unwrap();
    let answers = [Some(Answer::Replace), None];
    let Conflict::Ask(details) = transfer.run(None, &answers).unwrap() else {
        panic!("expected Conflict::Ask when file-level Replace All meets existing directory");
    };
    assert!(details.type_mismatch());
    assert_eq!(
        fs::read_to_string(dst.join("victim/important.txt")).unwrap(),
        "do-not-trash"
    );

    // End-to-end Engine::run: file-vs-file conflict must not count file-vs-dir in other_conflicts,
    // and Apply-to-all for files must still prompt on the file-vs-dir collision.
    let mut engine = Engine::default();
    let job = Job::new(
        Kind::Copy,
        vec![src.join("a.txt"), src.join("victim")],
        Some(dst.clone()),
    );

    let (mut job, notice) = engine.run(job);
    let Notice::Conflict(details) = notice else {
        panic!("expected file conflict for a.txt");
    };
    assert_eq!(details.destination, dst.join("a.txt"));
    assert!(!details.type_mismatch());
    assert_eq!(details.other_conflicts, 0);

    job.answer(Answer::Keep, Some(false));
    let (mut job, notice) = engine.run(job);

    let Notice::Conflict(details) = notice else {
        panic!("expected explicit conflict prompt for file-vs-directory collision");
    };
    assert_eq!(details.destination, dst.join("victim"));
    assert!(details.type_mismatch());
    assert_eq!(details.other_conflicts, 0);
    assert_eq!(
        fs::read_to_string(dst.join("victim/important.txt")).unwrap(),
        "do-not-trash"
    );

    job.answer(Answer::Skip, None);
    let (_job, notice) = engine.run(job);
    assert!(matches!(notice, Notice::Done("ok")));
    assert_eq!(
        fs::read_to_string(dst.join("victim/important.txt")).unwrap(),
        "do-not-trash"
    );
}

#[test]
fn replace_all_also_asks_on_dir_vs_existing_file_collision() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-h47-rev-").unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(src.join("mixed")).unwrap();
    fs::create_dir_all(&dst).unwrap();

    fs::write(src.join("mixed/child.txt"), "inside").unwrap();
    fs::write(dst.join("mixed"), "existing-file").unwrap();

    let progress = Progress::default();
    let mut cache = BatchCache::default();
    let mut sharing = Sharing::default();
    let src_mixed = src.join("mixed");
    let dst_mixed = dst.join("mixed");
    let transfer = Transfer::new(
        Kind::Copy,
        &src_mixed,
        &dst_mixed,
        &progress,
        &mut cache,
        &mut sharing,
    )
    .unwrap();
    let answers = [Some(Answer::Replace), None];
    let Conflict::Ask(details) = transfer.run(None, &answers).unwrap() else {
        panic!("expected Conflict::Ask when file-level Replace All meets dir-vs-file collision");
    };
    assert!(details.type_mismatch());
    assert_eq!(
        fs::read_to_string(dst.join("mixed")).unwrap(),
        "existing-file"
    );
}

#[test]
fn read_only_folder_is_copied_with_its_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-read-only-").unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(source.join("file"), b"content").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o555)).unwrap();

    let job = Job::new(Kind::Copy, vec![source], Some(target.clone()));
    let (_, notice) = Engine::default().run(job);

    assert!(matches!(notice, Notice::Done("ok")));
    let copied = target.join("source");
    assert_eq!(fs::read(copied.join("file")).unwrap(), b"content");
    assert_eq!(
        copied.metadata().unwrap().permissions().mode() & 0o777,
        0o555
    );
    assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
}

#[test]
fn missing_copy_source_does_not_change_the_error() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-error-").unwrap();
    let source = dir.path().join("No space left: on disk");
    let target = dir.path().join("target");
    fs::create_dir(&target).unwrap();
    let job = Job::new(Kind::Copy, vec![source.clone()], Some(target));
    let (job, notice) = Engine::default().run(job);
    let Notice::Error(cause) = notice else {
        panic!("expected missing source error")
    };

    assert_eq!(job.failed_source.as_ref(), Some(&source));
    assert!(!cause.contains("No space left"));
    assert_eq!(cause, source.metadata().unwrap_err().to_string());
}
