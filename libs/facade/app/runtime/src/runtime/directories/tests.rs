use super::*;
use std::{fs, os::unix::fs::symlink, time::Duration};
use stilra_sys::event::wait_readable;
use stilra_test::Sandbox;

/// Replaces the link at `path` in one step, as a Nix profile switch does.
fn switch(path: &Path, target: &str) {
    let next = path.with_extension("next");
    symlink(target, &next).unwrap();
    fs::rename(next, path).unwrap();
}

fn pending(watch: &DirectoryWatch) -> bool {
    wait_readable(std::os::fd::AsFd::as_fd(watch), Duration::ZERO).unwrap()
}

/// `profile -> generation-1 -> store/one`, with applications in both store trees.
fn profile() -> (Sandbox, Directories, PathBuf) {
    let sandbox = Sandbox::new("linked-directories");
    for name in ["one", "two"] {
        sandbox.create_dir(format!("store/{name}/share/applications"));
    }
    let root = sandbox.path().to_path_buf();
    symlink("store/one", root.join("generation-1")).unwrap();
    symlink("store/two", root.join("generation-2")).unwrap();
    symlink("generation-1", root.join("profile")).unwrap();
    let directories = Directories::new(&[root.join("profile/share/applications")]).unwrap();
    (sandbox, directories, root)
}

#[test]
fn a_replaced_link_leads_to_the_new_directory() {
    let (_sandbox, mut directories, root) = profile();
    // What the panel used before: it follows the links once and hears nothing of the switch.
    let mut direct = DirectoryWatch::new(&[root.join("profile/share/applications")]).unwrap();

    switch(&root.join("profile"), "generation-2");
    assert!(!direct.changed().unwrap());
    assert!(directories.links_changed().unwrap());
    assert!(
        !directories.links_changed().unwrap(),
        "one switch, one change"
    );
    assert!(!directories.entries_changed().unwrap());

    fs::write(root.join("store/two/share/applications/new.desktop"), "").unwrap();
    assert!(directories.entries_changed().unwrap());
    fs::write(root.join("store/one/share/applications/old.desktop"), "").unwrap();
    assert!(
        !directories.entries_changed().unwrap(),
        "the old tree is let go"
    );

    // The second link of the chain counts as much as the first.
    switch(&root.join("generation-2"), "store/one");
    assert!(directories.links_changed().unwrap());
}

#[test]
fn unrelated_names_beside_a_link_change_nothing() {
    let (_sandbox, mut directories, root) = profile();
    fs::write(root.join("notes"), "").unwrap();
    assert!(!directories.links_changed().unwrap());

    // The same directory through a new link needs no reload either.
    switch(&root.join("profile"), "store/one");
    assert!(!directories.links_changed().unwrap());

    let entry = root.join("store/one/share/applications/a.desktop");
    fs::write(&entry, "").unwrap();
    assert!(directories.entries_changed().unwrap());
    fs::set_permissions(&entry, fs::metadata(&entry).unwrap().permissions()).unwrap();
    assert!(!directories.entries_changed().unwrap());
    assert!(!pending(&directories.entries));
    // `links` also hears other names in `/tmp`: drain it, none may count.
    assert!(!directories.links_changed().unwrap());
}

#[test]
fn a_directory_created_later_is_found_and_its_loss_is_noticed() {
    let sandbox = Sandbox::new("late-directories");
    let path = sandbox.path().join("share/applications");
    let mut directories = Directories::new(std::slice::from_ref(&path)).unwrap();

    fs::create_dir(sandbox.path().join("share")).unwrap();
    assert!(!directories.links_changed().unwrap(), "not there yet");
    fs::create_dir(&path).unwrap();
    assert!(directories.links_changed().unwrap());
    fs::write(path.join("a.desktop"), "").unwrap();
    assert!(directories.entries_changed().unwrap());

    fs::remove_dir_all(&path).unwrap();
    assert!(directories.entries_changed().unwrap());
    fs::create_dir(&path).unwrap();
    assert!(directories.links_changed().unwrap());
}

#[test]
fn looping_links_end() {
    let sandbox = Sandbox::new("looping-directories");
    symlink("b", sandbox.path().join("a")).unwrap();
    symlink("a", sandbox.path().join("b")).unwrap();
    let directories = Directories::new(&[sandbox.path().join("a/applications")]).unwrap();
    assert!(directories.reached.is_empty());
}

#[test]
fn replacing_a_regular_ancestor_rebinds_the_same_path() {
    let sandbox = Sandbox::new("regular-ancestor");
    let path = sandbox.path().join("share/applications");
    fs::create_dir_all(&path).unwrap();
    let mut directories = Directories::new(std::slice::from_ref(&path)).unwrap();
    let old = sandbox.path().join("old");
    fs::rename(sandbox.path().join("share"), &old).unwrap();
    fs::create_dir_all(&path).unwrap();
    assert!(directories.links_changed().unwrap());
    fs::write(old.join("applications/stale"), "").unwrap();
    assert!(!directories.entries_changed().unwrap());
    fs::write(path.join("new"), "").unwrap();
    assert!(directories.entries_changed().unwrap());
}

#[test]
fn replacing_a_directory_while_it_is_open_rebinds_before_close() {
    let sandbox = Sandbox::new("held-directory");
    let path = sandbox.create_dir("applications");
    let mut directories = Directories::new(std::slice::from_ref(&path)).unwrap();
    let held = fs::File::open(&path).unwrap();
    fs::remove_dir(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(directories.links_changed().unwrap());
    fs::write(path.join("new"), "").unwrap();
    assert!(directories.entries_changed().unwrap());
    drop(held);
}

#[test]
fn exchanged_sibling_directories_keep_both_watches() {
    let sandbox = Sandbox::new("exchanged-directories");
    let first = sandbox.create_dir("first");
    let second = sandbox.create_dir("second");
    let staging = sandbox.path().join("moved");
    let mut directories = Directories::new(&[first.clone(), second.clone()]).unwrap();
    fs::rename(&first, &staging).unwrap();
    fs::rename(&second, &first).unwrap();
    fs::rename(&staging, &second).unwrap();
    assert!(directories.links_changed().unwrap());
    assert!(!directories.links_changed().unwrap());
    directories.entries_changed().unwrap();
    for path in [first, second] {
        fs::write(path.join("new"), "").unwrap();
        assert!(directories.entries_changed().unwrap());
    }
}
