use std::{
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use stilra_test::Sandbox;

use super::*;
use crate::search::{file_cache::encode, files::FileNames};

/// A home tree with an old modification time everywhere, and its index.
struct Tree {
    sandbox: Sandbox,
    roots: Vec<(PathBuf, bool)>,
    blob: Vec<u8>,
}

impl Tree {
    fn new(directories: usize) -> Self {
        let sandbox = Sandbox::new("file-index-unchanged");
        let home = sandbox.create_dir("home");
        fs::write(home.join("a.txt"), "").unwrap();
        for index in 0..directories {
            let deep = sandbox.create_dir(format!("home/d{index}/deep"));
            fs::write(deep.join("b.txt"), "").unwrap();
        }
        let games = sandbox.create_dir("library/common");
        sandbox.create_dir("library/common/Game");

        let mut tree = Self {
            sandbox,
            roots: vec![(home, true), (games, false)],
            blob: Vec::new(),
        };
        tree.age(directories, 7200);
        tree.index();
        tree
    }

    /// Give every directory one modification time, far enough back to be trusted.
    fn age(&self, directories: usize, seconds: u64) {
        let mut paths = vec!["home".to_owned(), "library/common".to_owned()];
        for index in 0..directories {
            paths.extend([format!("home/d{index}"), format!("home/d{index}/deep")]);
        }
        for path in paths {
            self.touch(&path, seconds);
        }
    }

    fn touch(&self, path: &str, seconds: u64) {
        let old = SystemTime::now() - Duration::from_secs(seconds);
        let file = fs::File::open(self.sandbox.join(path)).unwrap();
        file.set_modified(old).unwrap();
    }

    fn index(&mut self) {
        let mut names = FileNames::recording(self.roots.clone());
        while !names.complete() {
            names.advance(64);
        }
        let paths: Vec<_> = self.roots.iter().map(|(path, _)| path.clone()).collect();
        self.blob = encode(&paths, &names.cached().unwrap());
    }

    fn unchanged(&self) -> bool {
        unchanged(&self.roots, &self.blob).expect("a readable cache")
    }
}

#[test]
fn an_untouched_tree_and_a_moved_time_with_the_same_names_are_unchanged() {
    let tree = Tree::new(3);
    assert!(tree.unchanged());

    // What replacing `~/.history` does to the home directory.
    fs::write(tree.sandbox.join("home/.history"), "").unwrap();
    assert!(tree.unchanged(), "too recent to trust, but the same names");
    tree.touch("home", 60);
    assert!(tree.unchanged(), "another time, but the same names");
}

#[test]
fn every_kind_of_change_is_found() {
    type Change = fn(&Sandbox);
    let changes: [(&str, Change); 7] = [
        ("a new file", |s| {
            fs::write(s.join("home/d1/deep/new.txt"), "").unwrap();
        }),
        ("a removed file", |s| {
            fs::remove_file(s.join("home/a.txt")).unwrap();
        }),
        ("a removed last directory", |s| {
            fs::remove_dir_all(s.join("home/d0")).unwrap();
        }),
        ("a renamed directory", |s| {
            fs::rename(s.join("home/d2"), s.join("home/e2")).unwrap();
        }),
        ("a file that became a directory", |s| {
            fs::remove_file(s.join("home/a.txt")).unwrap();
            fs::create_dir(s.join("home/a.txt")).unwrap();
        }),
        ("a new game", |s| {
            fs::create_dir(s.join("library/common/Other")).unwrap();
        }),
        ("a library that went away", |s| {
            fs::rename(s.join("library"), s.join("gone")).unwrap();
        }),
    ];

    for (what, change) in changes {
        let tree = Tree::new(3);
        change(&tree.sandbox);
        assert!(!tree.unchanged(), "missed {what}");
    }
}

#[test]
fn directories_missing_from_the_index_are_tried_again() {
    // A library mounted after the index was made.
    let mut tree = Tree::new(2);
    let mounted = tree.sandbox.join("later");
    tree.roots.push((mounted.clone(), false));
    tree.index();
    assert!(tree.unchanged(), "still not there");
    fs::create_dir(&mounted).unwrap();
    assert!(!tree.unchanged());

    // A directory that could not be read. Root reads everything, so take the listing away
    // from the index instead of the permission from the directory when running as root.
    let mut tree = Tree::new(2);
    let locked = tree.sandbox.join("home/d1");
    let mode = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let blocked = fs::read_dir(&locked).is_err();
    tree.index();
    assert!(tree.unchanged(), "nothing moved");
    mode(0o755);
    assert_eq!(tree.unchanged(), !blocked, "readable again");
}

/// Two changes within one tick of the file system's clock leave the same time behind.
#[test]
fn a_change_in_the_same_clock_tick_as_the_index_is_found() {
    let mut tree = Tree::new(2);
    let directory = tree.sandbox.join("home/d1");
    fs::write(directory.join("before.txt"), "").unwrap();
    let tick = SystemTime::now();
    let set = || {
        let file = fs::File::open(&directory).unwrap();
        file.set_modified(tick).unwrap();
    };

    set();
    tree.index();
    assert!(tree.unchanged());

    fs::rename(directory.join("before.txt"), directory.join("after.txt")).unwrap();
    set();
    assert!(!tree.unchanged());
}

#[test]
fn many_moved_times_ask_for_a_new_index_with_the_new_states() {
    let directories = REREAD_LIMIT;
    let mut tree = Tree::new(directories);
    assert!(tree.unchanged());
    tree.age(directories, 3600);
    assert!(!tree.unchanged());
    tree.index();
    assert!(tree.unchanged());
}

#[test]
fn damaged_caches_and_other_roots_are_refused() {
    let tree = Tree::new(2);
    let elsewhere = [(tree.sandbox.join("elsewhere"), true)];
    assert_eq!(unchanged(&elsewhere, &tree.blob), None);
    assert_eq!(unchanged(&tree.roots, b"other"), None);

    for length in 0..tree.blob.len() {
        assert_ne!(unchanged(&tree.roots, &tree.blob[..length]), Some(true));
    }
}
