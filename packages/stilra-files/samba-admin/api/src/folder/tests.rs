use super::{list, *};
use stilra_os_files::file_tree::Stage;
use stilra_sys::peercred::effective_uid;

fn record(path: &Path, place: Option<Place>) -> Record {
    Record {
        export: Export {
            owner: "alex".into(),
            name: "Photos".into(),
            path: path.into(),
            readers: vec![],
            writers: vec![],
            available: crate::Availability::Private,
        },
        place,
    }
}

#[test]
fn a_reused_inode_with_another_birth_time_is_another_folder() {
    let identity = |inode, born| Identity { inode, born };
    let first = identity(12, Some((100, 5)));
    assert!(first.same(first));
    assert!(!first.same(identity(12, Some((100, 6)))));
    assert!(!first.same(identity(13, Some((100, 5)))));
    // A file system without birth times still tells inodes apart.
    assert!(first.same(identity(12, None)));
    assert!(!first.same(identity(13, None)));
    for place in [
        Place {
            folder: first,
            home: identity(2, None),
        },
        Place {
            folder: identity(7, None),
            home: first,
        },
    ] {
        assert_eq!(Place::parse(&place.text()), Some(place));
    }
    for bad in ["", "12", "12@5 2", "x 2", "12@a.b 2", "12 2 3"] {
        assert_eq!(Place::parse(bad), None, "{bad}");
    }
}

#[test]
fn a_missing_folder_is_gone_only_while_its_home_is_there() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".samba-folder-").unwrap();
    let uid = effective_uid();
    let home = stage.path();
    let here = |path: &Path| Identity::of(&fs::symlink_metadata(path).unwrap());
    let place = Place {
        folder: Identity {
            inode: 1,
            born: None,
        },
        home: here(home),
    };
    let missing = home.join("Photos");
    assert_eq!(
        record(&missing, Some(place)).standing(uid, home),
        Standing::Gone
    );
    // The bare directory below a home that is not mounted.
    let elsewhere = Place {
        home: place.folder,
        ..place
    };
    assert_eq!(
        record(&missing, Some(elsewhere)).standing(uid, home),
        Standing::Unknown
    );
    assert_eq!(
        record(&missing, Some(place)).standing(uid.wrapping_add(1), home),
        Standing::Unknown
    );
    assert_eq!(
        record(&missing, Some(place)).standing(uid, &home.join("gone")),
        Standing::Unknown
    );
    // A link or a file in its place was never shared.
    std::os::unix::fs::symlink("/", &missing).unwrap();
    assert_eq!(
        record(&missing, Some(place)).standing(uid, home),
        Standing::Gone
    );
}

#[test]
fn an_old_entry_waits_for_the_mounts_fstab_promises() {
    let table = b"# comment\n/dev/a / ext4 defaults 0 1\n/dev/b /home/alex ext4 x 0 2\n/dev/c /home/bob ext4 x 0 2\n/dev/d none swap x 0 0\n";
    let root = "21 1 8:1 / / rw - ext4 /dev/a rw\n";
    let home = Path::new("/home/alex");
    assert!(!mounted(table, root.as_bytes(), home));
    let both = format!("{root}22 21 8:2 / /home/alex rw - ext4 /dev/b rw\n");
    assert!(mounted(table, both.as_bytes(), home));
}

#[test]
fn only_plain_paths_in_the_home_are_accepted() {
    let home = Path::new("/home/alex");
    for path in ["/home/alex/Photos", "/home/alex/a b/%U", "/home/alex"] {
        assert_eq!(within(home, path), Ok(()), "{path}");
    }
    for path in [
        "",
        "/",
        "home/alex/Photos",
        "/home/alexandra/Photos",
        "/home/bob/Photos",
        "/home/alex/../bob/Photos",
        "/home/alex/./Photos",
        "/home/alex//Photos",
        "/home/alex/Photos/",
        "/home/alex/a\nb",
        &format!("/home/alex/{}", "x".repeat(4096)),
    ] {
        assert_eq!(within(home, path), Err(Error::Invalid), "{path}");
    }
}

#[test]
fn recorded_folders_stay_out_of_the_list_an_older_helper_reads() {
    let place = Place::parse("31@1700000000.7 2").unwrap();
    let shared = record(Path::new("/home/alex/My photos"), Some(place));
    let older = record(Path::new("/home/alex/Music"), None);
    let records = [shared.clone(), older.clone()];
    let text = list::encode(&list::of(&records));
    assert_eq!(text, "alex 31@1700000000.7 2 /home/alex/My photos\n");
    let entries = list::decode(text.as_bytes()).unwrap();
    let exports = vec![shared.export.clone(), older.export];
    assert_eq!(list::join(exports, &entries), records);
    // The same path of another owner has no folder.
    let mut erik = shared.export;
    erik.owner = "erik".into();
    assert_eq!(list::join(vec![erik], &entries)[0].place, None);
    assert_eq!(list::decode(b""), Some(vec![]));
    for bad in [
        "alex 31 2\n",
        "alex x 2 /home/alex/a\n",
        "alex 31 2 /a",
        "\n",
    ] {
        assert_eq!(list::decode(bad.as_bytes()), None, "{bad:?}");
    }
}

#[test]
fn a_new_folder_replaces_the_recorded_one_and_others_wait_for_the_list() {
    let place = |text| Place::parse(text).unwrap();
    let photos = |text| record(Path::new("/home/alex/Photos"), Some(place(text)));
    let music = record(Path::new("/home/alex/Music"), Some(place("5 2")));
    let old = list::of(&[photos("3 2"), music.clone()]);
    let merged = list::with_older(&[photos("9 2")], old);
    assert_eq!(merged, list::of(&[photos("9 2"), music]));
}
