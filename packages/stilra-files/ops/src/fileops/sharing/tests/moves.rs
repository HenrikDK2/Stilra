//! Folders that are replaced, merged, moved or undone.
use super::*;

#[test]
fn undo_of_a_new_or_copied_folder_ends_the_share_it_got() {
    let mut setup = Setup::new();
    let fresh = setup.path("Fresh");
    setup.done(Job::new(Kind::Folder, vec![fresh.clone()], None));
    setup.share("Fresh", Keeper::Helper);
    // A folder in use stays, and so does its share.
    fs::write(fresh.join("kept"), "").unwrap();
    let (job, notice) = setup.run(Job::new(Kind::Undo, vec![], None));
    assert!(matches!(notice, Notice::Error(_)));
    drop(job);
    assert!(setup.withdrawn().is_empty());
    fs::remove_file(fresh.join("kept")).unwrap();
    setup.done(Job::new(Kind::Undo, vec![], None));
    assert!(!fresh.exists());
    assert_eq!(setup.withdrawn(), [fresh.as_path()]);

    let target = setup.path("Target");
    fs::create_dir(&target).unwrap();
    let photos = setup.path("Photos");
    setup.done(Job::new(Kind::Copy, vec![photos], Some(target.clone())));
    setup.share("Target/Photos", Keeper::Helper);
    setup.done(Job::new(Kind::Undo, vec![], None));
    assert!(!target.join("Photos").exists());
    assert_eq!(setup.withdrawn()[1..], [target.join("Photos")]);
    assert_eq!(setup.shared(), [setup.path("Photos")]);
}

#[test]
fn a_replacement_never_inherits_the_share_and_a_merge_keeps_it() {
    for kind in [Kind::Copy, Kind::Move] {
        let mut setup = Setup::new();
        let source = setup.path("from");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("Photos"), "a file").unwrap();
        let job = Job::new(kind, vec![source.join("Photos")], Some(setup.path("")));
        setup.answered(job, Answer::Replace);
        assert!(setup.path("Photos").is_file());
        assert_eq!(setup.withdrawn(), [setup.path("Photos")]);
        setup.done(Job::new(Kind::Undo, vec![], None));
        assert!(setup.path("Photos/one").exists() && setup.shared().is_empty());

        let mut setup = Setup::new();
        let source = setup.path("from");
        fs::create_dir_all(source.join("Photos")).unwrap();
        fs::write(source.join("Photos/two"), "2").unwrap();
        let job = Job::new(kind, vec![source.join("Photos")], Some(setup.path("")));
        setup.answered(job, Answer::Merge);
        assert!(setup.path("Photos/two").exists());
        assert_eq!(setup.shared(), [setup.path("Photos")]);
    }
}

#[test]
fn a_moved_folder_loses_its_share_once_the_job_is_over() {
    let mut setup = Setup::new();
    let photos = setup.path("Photos");
    let target = setup.path("Target");
    fs::create_dir(&target).unwrap();
    let job = Job::new(Kind::Move, vec![photos.clone()], Some(target.clone()));
    let moved = setup.done(job);
    assert!(target.join("Photos/one").exists());
    assert!(setup.shared().is_empty() && setup.withdrawn().is_empty());
    assert_eq!(moved.sharing_summary().as_deref(), Some(ENDED));
    // Back in place it stays unshared; renaming a parent counts as moving.
    setup.done(Job::new(Kind::Undo, vec![], None));
    assert!(photos.exists() && setup.shared().is_empty());
    fs::create_dir(target.join("Inner")).unwrap();
    setup.share("Target/Inner", Keeper::Helper);
    let renamed = setup.path("Renamed");
    setup.done(Job::new(Kind::Rename, vec![target], Some(renamed)));
    assert!(setup.shared().is_empty());
    assert_eq!(setup.fake.0.lock().unwrap().pruned, 2);
}
