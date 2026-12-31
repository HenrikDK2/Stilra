use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::{ffi::OsStringExt, fs::symlink},
};

use files_core::{Column, Kind, Sort};

use super::{INLINE_STAT_LIMIT, Sizing, list_sized, list_with_sizes};

#[test]
fn size_listing_reuses_only_current_folder_sizes_and_preserves_native_names() {
    let dir =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".sized-").unwrap();
    let root = dir.path();
    let name = OsString::from_vec(vec![b'f', 0xff]);
    fs::write(root.join(&name), b"abc").unwrap();
    fs::create_dir(root.join("current")).unwrap();
    fs::create_dir(root.join("changed")).unwrap();
    symlink("current", root.join("link")).unwrap();

    let mut sizing = Sizing::default();
    for folder in ["current", "changed", "link"] {
        let data = super::super::read_metadata(&mut root.to_owned(), folder.as_ref()).unwrap();
        let modified = if folder == "changed" {
            Some(-1)
        } else {
            data.modified
        };
        sizing.known.insert(folder.into(), (42, modified));
    }
    let entries = list_sized(root, &sizing).unwrap();
    let find = |name: &OsStr| {
        entries
            .all()
            .find(|&id| entries.name(id) == Some(name))
            .unwrap()
    };
    assert_eq!(entries.len(), 4);
    assert_eq!(entries.size(find(&name)), Some(3));
    assert_eq!(entries.size(find("current".as_ref())), Some(42));
    assert!(entries.needs_directory_size(find("current".as_ref())));
    assert!(entries.needs_directory_size(find("changed".as_ref())));
    assert_eq!(entries.kind(find("link".as_ref())), Some(Kind::Link));
}

#[test]
fn descendant_growth_reorders_cached_directory_on_revisit() {
    let root =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".sized-growth-")
            .unwrap();
    let leaf = root.path().join("a/nested/file");
    fs::create_dir_all(leaf.parent().unwrap()).unwrap();
    fs::create_dir(root.path().join("b")).unwrap();
    fs::write(&leaf, b"a").unwrap();
    let mut cached = Sizing::default();
    for (folder, size) in [("a", 1), ("b", 3)] {
        let data =
            super::super::read_metadata(&mut root.path().to_owned(), folder.as_ref()).unwrap();
        cached.known.insert(folder.into(), (size, data.modified));
    }

    fs::write(&leaf, b"larger").unwrap();
    for fused in [false, true] {
        let mut entries = stilra_sys::opt::with_opt("files-list-fused-stat", fused, || {
            list_sized(root.path(), &cached)
        })
        .unwrap();
        entries.view(
            Sort {
                column: Column::Size,
                ..Default::default()
            },
            false,
            "",
        );
        let a = entries.find("a".as_ref()).unwrap();
        assert_eq!(entries.visible()[0], a);
        assert!(entries.needs_directory_size(a));
        assert_eq!(
            entries.set_directory_size(a, Some(leaf.metadata().unwrap().len())),
            Some((0, 1))
        );
        assert_eq!(entries.visible()[1], a);
    }
}

#[test]
fn inline_list_populates_file_sizes_and_cached_folders_when_under_limit() {
    let root =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".inline-small-")
            .unwrap();
    fs::write(root.path().join("hello.txt"), b"12345").unwrap();
    fs::create_dir(root.path().join("sub")).unwrap();
    let sub_meta =
        super::super::read_metadata(&mut root.path().to_owned(), "sub".as_ref()).unwrap();
    let mut sizing = Sizing::default();
    sizing
        .known
        .insert(OsString::from("sub"), (999, sub_meta.modified));

    for fused in [false, true] {
        let (entries, complete) = stilra_sys::opt::with_opt("files-list-fused-stat", fused, || {
            list_with_sizes(root.path(), &sizing)
        })
        .unwrap();
        assert!(complete);
        let file_id = entries
            .all()
            .find(|&id| entries.name(id) == Some(OsStr::new("hello.txt")))
            .unwrap();
        let sub_id = entries
            .all()
            .find(|&id| entries.name(id) == Some(OsStr::new("sub")))
            .unwrap();
        assert_eq!(entries.size(file_id), Some(5));
        assert!(entries.modified(file_id).is_some());
        assert_eq!(entries.size(sub_id), Some(999));
        assert!(entries.needs_directory_size(sub_id));
    }
}

#[test]
fn inline_list_stops_at_limit_and_reports_incomplete_for_huge_folders() {
    let root =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".inline-huge-")
            .unwrap();
    let total = INLINE_STAT_LIMIT + 12;
    for index in 0..total {
        fs::write(root.path().join(format!("f-{index:05}")), b"x").unwrap();
    }

    let (entries, complete) = list_with_sizes(root.path(), &Sizing::default()).unwrap();
    assert!(!complete);
    assert_eq!(entries.len(), total);
    let stated = entries
        .all()
        .filter(|&id| entries.size(id).is_some())
        .count();
    assert_eq!(stated, INLINE_STAT_LIMIT);
}
