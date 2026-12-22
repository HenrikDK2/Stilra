//! Sharing that can't end, and deletions that stop after it did.
use super::*;

#[test]
fn a_folder_stays_while_its_sharing_cannot_be_stopped() {
    let mut setup = Setup::new();
    let photos = setup.path("Photos");
    setup.fake.0.lock().unwrap().broken = true;
    for job in [
        Job::new(Kind::Trash, vec![photos.clone()], None),
        Job::prepare_delete(vec![photos.clone()]).unwrap(),
    ] {
        let (mut job, notice) = setup.run(job);
        let Notice::Error(message) = notice else {
            panic!("the folder went away");
        };
        assert!(message.contains("Sharing couldn’t be stopped"), "{message}");
        assert!(!job.can_elevate());
        assert!(photos.join("one").exists());
        // The helper closed access but didn't finish: Retry must ask again,
        // though nothing is listed any more.
        assert!(setup.shared().is_empty());
        job.answer(Answer::Retry, None);
        let (_, notice) = setup.engine.run(job);
        assert!(matches!(notice, Notice::Error(_)));
        assert!(photos.exists());
        setup.share("Photos", Keeper::Helper);
    }
    let (mut job, _) = setup.run(Job::new(Kind::Trash, vec![photos.clone()], None));
    setup.fake.0.lock().unwrap().broken = false;
    job.answer(Answer::Retry, None);
    let (job, notice) = setup.engine.run(job);
    setup.expect_ok(job, notice);
    assert_eq!(setup.withdrawn(), [photos.as_path()]);
    assert!(!photos.exists());
    setup.done(Job::new(Kind::Undo, vec![], None));
}

#[test]
fn a_folder_that_stays_unshared_is_named_with_the_error() {
    let mut setup = Setup::new();
    let photos = setup.path("Photos");
    let mut job = Job::prepare_delete(vec![photos.clone()]).unwrap();
    job.sharing = Sharing::with(Box::new(setup.fake.clone()));
    let item = job.pending.pop_front().unwrap();
    job.note_failure(&item, &io::Error::from_raw_os_error(13));
    job.defer(item);
    // The administrator prompt is dismissed.
    let notice = job.flush_with(|_| Err(io::ErrorKind::Interrupted.into()));
    assert!(matches!(notice, Some(Notice::Error(_))));
    job.sharing.stopped();
    assert_eq!(job.left_unshared(), Some("“Photos” is no longer shared."));
    assert!(photos.exists());
    // Gone after all: nothing to say about it.
    job.answer(Answer::Retry, None);
    let (job, notice) = setup.engine.run(job);
    let mut job = setup.expect_ok(job, notice);
    job.sharing.stopped();
    assert_eq!(job.left_unshared(), None);
}

#[test]
fn a_cancel_while_sharing_ends_does_not_leave_the_folder_unshared() {
    let mut setup = Setup::new();
    let photos = setup.path("Photos");
    let other = setup.path("other");
    fs::write(&other, "").unwrap();
    let job = Job::new(Kind::Trash, vec![photos.clone(), other.clone()], None);
    setup.cancel_while_ending(&job);
    let (_, notice) = setup.run(job);
    assert!(matches!(notice, Notice::Done("cancel")));
    assert!(!photos.exists(), "its sharing had ended");
    assert!(other.exists(), "the rest is cancelled");
}

#[test]
fn administrator_delete_ends_sharing_first() {
    let setup = Setup::new();
    let photos = setup.path("Photos");
    let mut job = Job::prepare_delete(vec![photos.clone()]).unwrap();
    job.sharing = Sharing::with(Box::new(setup.fake.clone()));
    let item = job.pending.pop_front().unwrap();
    let denied = io::Error::from_raw_os_error(13);
    job.note_failure(&item, &denied);
    job.defer(item);
    let fake = setup.fake.clone();
    let remove = |targets: &[(PathBuf, Seen)]| {
        assert!(fake.0.lock().unwrap().folders.is_empty());
        fs::remove_dir_all(&targets[0].0)
    };
    assert!(job.flush_with(remove).is_none());
    assert_eq!(setup.withdrawn(), [photos.as_path()]);
    assert!(!photos.exists());
    // Broken sharing never reaches the prompt.
    let setup = Setup::new();
    setup.fake.0.lock().unwrap().broken = true;
    let mut job = Job::prepare_delete(vec![setup.path("Photos")]).unwrap();
    job.sharing = Sharing::with(Box::new(setup.fake.clone()));
    let item = job.pending.pop_front().unwrap();
    job.note_failure(&item, &denied);
    job.defer(item);
    let notice = job.flush_with(|_| panic!("asked to delete a shared folder"));
    assert!(matches!(notice, Some(Notice::Error(m)) if m.contains("Sharing")));
}
