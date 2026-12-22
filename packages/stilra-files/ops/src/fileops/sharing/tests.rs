use std::{
    fs,
    os::unix::fs::symlink,
    sync::{Arc, Mutex},
};

use stilra_os::{file_tree::Stage, permissions::Seen};

use super::super::{Answer, Engine, Job, Kind, Notice};
use super::*;

#[derive(Default)]
struct Shares {
    folders: Vec<Folder>,
    asked: usize,
    /// Every folder that was still there when its sharing ended.
    withdrawn: Vec<PathBuf>,
    pruned: usize,
    broken: bool,
}

/// Sharing without Samba. The test keeps the other handle.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Shares>>);

impl Registry for Fake {
    fn folders(&mut self) -> io::Result<Vec<Folder>> {
        let mut shares = self.0.lock().unwrap();
        shares.asked += 1;
        Ok(shares.folders.clone())
    }

    fn withdraw(&mut self, path: &Path, _: &[Folder]) -> io::Result<()> {
        assert!(path.is_dir(), "sharing ends before the folder goes");
        let mut shares = self.0.lock().unwrap();
        // Access is closed even when a later step of the helper fails.
        shares
            .folders
            .retain(|f| f.keeper == Keeper::System || !f.path.starts_with(path));
        if shares.broken {
            return Err(io::Error::other("no answer"));
        }
        shares.withdrawn.push(path.into());
        Ok(())
    }

    fn prune(&mut self, _: &[Folder]) -> io::Result<()> {
        let mut shares = self.0.lock().unwrap();
        shares.pruned += 1;
        shares.folders.retain(|f| f.path.exists());
        Ok(())
    }
}

/// A folder with a shared `Photos` that holds a file.
struct Setup {
    stage: Stage,
    fake: Fake,
    engine: Engine,
}

impl Setup {
    fn new() -> Self {
        // Beside the home's own Trash: a Trash for all of /tmp would show up
        // in every Files that runs at the same time.
        let data = stilra_os::xdg::data_home().unwrap();
        fs::create_dir_all(&data).unwrap();
        let stage = Stage::with_prefix(&data, ".sharing-").unwrap();
        let setup = Self {
            fake: Fake::default(),
            engine: Engine::default(),
            stage,
        };
        fs::create_dir(setup.path("Photos")).unwrap();
        fs::write(setup.path("Photos/one"), "1").unwrap();
        setup.share("Photos", Keeper::Helper);
        setup
    }

    fn path(&self, name: &str) -> PathBuf {
        self.stage.path().canonicalize().unwrap().join(name)
    }

    fn share(&self, name: &str, keeper: Keeper) {
        let folder = Folder {
            name: name.into(),
            path: self.path(name),
            keeper,
            people: vec!["anna".into(), "bob".into()],
        };
        self.fake.0.lock().unwrap().folders.push(folder);
    }

    fn shared(&self) -> Vec<PathBuf> {
        let shares = self.fake.0.lock().unwrap();
        shares.folders.iter().map(|f| f.path.clone()).collect()
    }

    fn withdrawn(&self) -> Vec<PathBuf> {
        self.fake.0.lock().unwrap().withdrawn.clone()
    }

    fn run(&mut self, mut job: Job) -> (Job, Notice) {
        job.sharing = Sharing::with(Box::new(self.fake.clone()));
        self.engine.run(job)
    }

    fn done(&mut self, job: Job) -> Job {
        let (job, notice) = self.run(job);
        self.expect_ok(job, notice)
    }

    fn expect_ok(&self, job: Job, notice: Notice) -> Job {
        match notice {
            Notice::Done("ok") => job,
            Notice::Done(status) => panic!("{status}"),
            Notice::Error(error) => panic!("{error}"),
            Notice::Conflict(_) => panic!("conflict"),
            Notice::ConfirmExtract => panic!("extract"),
        }
    }

    /// Runs `job` and gives `answer` to the conflict it stops at.
    fn answered(&mut self, job: Job, answer: Answer) -> Job {
        let (mut job, notice) = self.run(job);
        assert!(matches!(notice, Notice::Conflict(_)));
        assert!(self.withdrawn().is_empty(), "nothing ends while asking");
        job.answer(answer, None);
        let (job, notice) = self.engine.run(job);
        self.expect_ok(job, notice)
    }
}

impl Drop for Setup {
    /// Take back out of Trash what this test left there.
    fn drop(&mut self) {
        let trash = stilra_os::xdg::data_home().unwrap().join("Trash");
        let stage = self.path("").display().to_string();
        for entry in fs::read_dir(trash.join("info")).into_iter().flatten() {
            let record = entry.unwrap().path();
            let ours = fs::read_to_string(&record).is_ok_and(|text| text.contains(&stage));
            if ours {
                let payload = trash.join("files").join(record.file_stem().unwrap());
                stilra_os::file_tree::remove(&payload).unwrap();
                fs::remove_file(record).unwrap();
            }
        }
    }
}

const ENDED: &str = "Sharing of “Photos” ended. 2 people lost access.";

#[test]
fn trash_undo_and_redo_never_bring_sharing_back() {
    let mut setup = Setup::new();
    let photos = setup.path("Photos");
    let trashed = setup.done(Job::new(Kind::Trash, vec![photos.clone()], None));
    assert!(!photos.exists());
    assert_eq!(setup.withdrawn(), [photos.as_path()]);
    assert_eq!(trashed.sharing_summary().as_deref(), Some(ENDED));
    assert!(trashed.ended_sharing());
    let undone = setup.done(Job::new(Kind::Undo, vec![], None));
    assert!(photos.join("one").exists());
    assert!(setup.shared().is_empty(), "restored unshared");
    assert_eq!(undone.sharing_summary(), None);
    // Shared again, Redo ends it again.
    setup.share("Photos", Keeper::Helper);
    setup.done(Job::new(Kind::Redo, vec![], None));
    assert!(!photos.exists());
    assert_eq!(setup.withdrawn(), [photos.as_path(), photos.as_path()]);
    setup.done(Job::new(Kind::Undo, vec![], None));
}

#[test]
fn permanent_delete_of_a_parent_ends_everything_below_it() {
    let mut setup = Setup::new();
    let holder = setup.path("Holder");
    fs::create_dir_all(holder.join("Deep/Trip")).unwrap();
    setup.share("Holder/Deep/Trip", Keeper::Helper);
    let job = Job::prepare_delete(vec![holder.clone()]).unwrap();
    setup.done(job);
    assert!(!holder.exists());
    assert_eq!(setup.withdrawn(), [holder.as_path()]);
    assert_eq!(setup.shared(), [setup.path("Photos")]);
}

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
fn a_skipped_folder_keeps_its_share() {
    let mut setup = Setup::new();
    let photos = setup.path("Photos");
    let (mut job, notice) = setup.run(Job::new(
        Kind::Trash,
        vec![setup.path("Missing"), photos.clone()],
        None,
    ));
    assert!(matches!(notice, Notice::Error(_)));
    job.answer(Answer::Cancel, None);
    setup.engine.run(job);
    assert_eq!(setup.shared(), [photos]);
    assert!(setup.withdrawn().is_empty());
}

#[test]
fn a_link_is_not_its_folder_but_a_linked_parent_is_seen_through() {
    let mut setup = Setup::new();
    let photos = setup.path("Photos");
    let link = setup.path("link");
    symlink(&photos, &link).unwrap();
    setup.done(Job::prepare_delete(vec![link.clone()]).unwrap());
    assert!(!link.exists() && photos.exists());
    assert_eq!(setup.shared(), [photos.as_path()]);
    let parent = setup.path("parent");
    symlink(setup.path(""), &parent).unwrap();
    setup.done(Job::prepare_delete(vec![parent.join("Photos")]).unwrap());
    assert!(!photos.exists());
    assert_eq!(setup.withdrawn(), [photos.as_path()]);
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

#[test]
fn system_shares_hold_nothing_up_and_are_mentioned() {
    let mut setup = Setup::new();
    let media = setup.path("Media");
    fs::create_dir(&media).unwrap();
    setup.share("Media", Keeper::System);
    let job = setup.done(Job::prepare_delete(vec![media.clone()]).unwrap());
    assert!(!media.exists() && setup.withdrawn().is_empty());
    assert_eq!(
        job.sharing_summary().as_deref(),
        Some("“Media” is still in the system’s Samba configuration.")
    );
}

#[test]
fn ordinary_deletes_ask_once_per_item_and_touch_nothing_else() {
    let mut setup = Setup::new();
    setup.fake.0.lock().unwrap().folders.clear();
    let files: Vec<_> = (0..20).map(|n| setup.path(&format!("file{n}"))).collect();
    for file in &files {
        fs::write(file, "").unwrap();
    }
    setup.done(Job::prepare_delete(files).unwrap());
    let shares = setup.fake.0.lock().unwrap();
    assert_eq!((shares.asked, shares.pruned), (20, 0));
}

mod moves;
