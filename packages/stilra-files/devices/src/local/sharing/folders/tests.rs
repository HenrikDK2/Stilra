#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{cell::Cell, os::unix::fs::symlink};

use stilra_os_files::file_tree::Stage;

use super::*;

pub(super) fn folder(name: &str, path: &str, keeper: Keeper, people: &[&str]) -> Folder {
    Folder {
        name: name.into(),
        path: path.into(),
        keeper,
        people: people.iter().map(|p| p.to_string()).collect(),
    }
}

#[test]
fn a_file_is_read_again_only_after_it_changed() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".share-list-").unwrap();
    let path = stage.path().join("list");
    let cache: Cache<String> = Mutex::new(None);
    let reads = Cell::new(0);
    let read = || {
        cached(&cache, &path, || {
            reads.set(reads.get() + 1);
            fs::read_to_string(&path)
        })
        .unwrap()
    };
    assert_eq!((read().as_str(), reads.get()), ("", 0), "missing");
    fs::write(&path, "one").unwrap();
    for _ in 0..3 {
        assert_eq!(read().as_str(), "one");
    }
    assert_eq!(reads.get(), 1);
    stilra_os_api::AtomicWrite::new(&path)
        .write(b"two")
        .unwrap();
    assert_eq!((read().as_str(), reads.get()), ("two", 2));
}

#[test]
fn only_whole_components_match_and_links_in_usershares_are_followed() {
    let shared = folder("Photos", "/home/alex/Photos", Keeper::Helper, &[]);
    for (path, inside) in [
        ("/home/alex/Photos", true),
        ("/home/alex", true),
        ("/home/alex/Photo", false),
        ("/home/alex/Photos/Trip", false),
    ] {
        assert_eq!(shared.is_in(Path::new(path)), inside, "{path}");
    }
    let stage = Stage::with_prefix(Path::new("/tmp"), ".share-list-").unwrap();
    let real = stage.path().join("real");
    fs::create_dir_all(real.join("Photos")).unwrap();
    symlink(&real, stage.path().join("link")).unwrap();
    let linked = stage.path().join("link/Photos");
    let usershare = folder("P", linked.to_str().unwrap(), Keeper::Usershare, &[]);
    assert!(usershare.is_in(&real));
}

#[test]
fn one_line_says_what_ended_and_what_stays() {
    let one = folder("Photos", "/h/a/Photos", Keeper::Helper, &["anna", "bob"]);
    let two = folder("Trip", "/h/a/Trip", Keeper::Helper, &["anna"]);
    let waiting = folder("New", "/h/a/New", Keeper::Invitation, &["carl"]);
    let system = folder("Media", "/srv/media", Keeper::System, &[]);
    let line = |ended: &[&Folder], kept: &[&Folder]| {
        let own = |list: &[&Folder]| list.iter().map(|f| (*f).clone()).collect::<Vec<_>>();
        summary(&own(ended), &own(kept)).unwrap_or_default()
    };
    assert_eq!(line(&[], &[]), "");
    assert_eq!(
        line(&[&one], &[]),
        "Sharing of “Photos” ended. 2 people lost access."
    );
    assert_eq!(
        line(&[&two], &[]),
        "Sharing of “Trip” ended. 1 person lost access."
    );
    assert_eq!(
        line(&[&one, &two, &waiting], &[]),
        "Sharing of 2 folders ended. 3 people lost access."
    );
    assert_eq!(line(&[&waiting], &[]), "1 invitation ended.");
    assert_eq!(
        line(&[], &[&system]),
        "“Media” is still in the system’s Samba configuration."
    );
}
