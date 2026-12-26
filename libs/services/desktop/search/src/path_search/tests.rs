use std::{
    cell::Cell,
    fs,
    os::unix::{ffi::OsStrExt, fs::symlink},
};

use stilra_test::Sandbox;

use super::*;

fn visible() -> Policy<'static> {
    Policy {
        hidden: false,
        normalization: Normalization::Lowercase,
        activity: None,
    }
}

#[test]
fn links_and_native_names_survive_without_following_a_replaced_child() {
    let sandbox = Sandbox::new("path-search-native");
    let root = sandbox.create_dir("tree");
    let outside = sandbox.create_dir("outside");
    let child = sandbox.create_dir("tree/needle-child");
    let invalid = |byte: u8| {
        root.join(std::ffi::OsStr::from_bytes(&[
            b'n', b'e', b'e', b'd', b'l', b'e', byte,
        ]))
    };
    for path in [invalid(0xfe), invalid(0xff), outside.join("needle-outside")] {
        fs::write(path, b"sample").unwrap();
    }

    symlink(&root, root.join("needle-cycle")).unwrap();
    let mut hits = Vec::new();
    let mut unreadable = Vec::new();
    scan(
        [root.clone()],
        "needle",
        visible(),
        || false,
        |event| match event {
            Event::Match(hit, _) => {
                if hit.path == child {
                    fs::rename(&child, sandbox.join("old-child")).unwrap();
                    symlink(&outside, &child).unwrap();
                }

                hits.push(hit);
            }
            Event::Unreadable(path, error) => unreadable.push((path, error.kind())),
        },
    )
    .unwrap();
    assert_eq!(hits.len(), 4);
    assert_eq!(unreadable.len(), 1);
    assert_eq!(unreadable[0].0, child);
    assert!(
        hits.iter()
            .any(|hit| hit.path == root.join("needle-cycle") && hit.kind == EntryKind::Link)
    );
    assert!(hits.iter().any(|hit| hit.path == invalid(0xfe)));
    assert!(hits.iter().any(|hit| hit.path == invalid(0xff)));
}

#[test]
fn cancellation_stops_before_emitting_another_candidate() {
    let sandbox = Sandbox::new("path-search-cancel");
    for index in 0..64 {
        fs::write(sandbox.join(format!("needle-{index}")), b"").unwrap();
    }

    let count = Cell::new(0);
    let result = scan(
        [sandbox.path().to_path_buf()],
        "needle",
        visible(),
        || count.get() > 0,
        |event| {
            assert!(matches!(event, Event::Match(..)));
            count.set(count.get() + 1);
        },
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(count.get(), 1);
}
