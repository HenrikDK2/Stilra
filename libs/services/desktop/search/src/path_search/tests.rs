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
        normalization: Normalization::Fold(fold::fold),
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

#[test]
fn bfs_discovers_shallow_matches_before_deep_subtrees() {
    let sandbox = Sandbox::new("path-search-bfs");
    let root = sandbox.create_dir("root");
    let deep = sandbox.create_dir("root/a/b/c/d");
    fs::write(deep.join("target-deep.txt"), b"").unwrap();
    fs::write(root.join("target-shallow.txt"), b"").unwrap();

    let mut discovered = Vec::new();
    scan(
        [root.clone()],
        "target",
        visible(),
        || false,
        |event| {
            if let Event::Match(hit, _) = event {
                discovered.push(hit.path);
            }
        },
    )
    .unwrap();
    assert_eq!(
        discovered,
        [
            root.join("target-shallow.txt"),
            deep.join("target-deep.txt")
        ]
    );
}

#[test]
fn virtual_fs_guard_blocks_kernel_roots_but_allows_nested_names() {
    assert!(walk::is_virtual_fs(Path::new("/proc")));
    assert!(walk::is_virtual_fs(Path::new("/proc/self")));
    assert!(walk::is_virtual_fs(Path::new("/sys")));
    assert!(walk::is_virtual_fs(Path::new("/dev")));
    assert!(!walk::is_virtual_fs(Path::new("/procedure")));
    assert!(!walk::is_virtual_fs(Path::new("/home/sam/proc")));
    assert!(!walk::is_virtual_fs(Path::new("/home/sam/sys")));
    assert!(!walk::is_virtual_fs(Path::new("/home/sam/dev")));

    // Never descends into /proc, /sys, or /dev even if passed directly as roots.
    let mut hits = 0;
    scan(
        [
            PathBuf::from("/proc"),
            PathBuf::from("/sys"),
            PathBuf::from("/dev"),
        ],
        "self",
        visible(),
        || false,
        |event| {
            if matches!(event, Event::Match(..)) {
                hits += 1;
            }
        },
    )
    .unwrap();
    assert_eq!(hits, 0);

    // Normal nested directories named proc/sys/dev still work.
    let sandbox = Sandbox::new("path-search-nested-proc");
    let root = sandbox.create_dir("work");
    for sub in ["proc", "sys", "dev"] {
        let dir = root.join(sub);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("needle.txt"), b"ok").unwrap();
    }

    let mut found = Vec::new();
    scan(
        [root],
        "needle",
        visible(),
        || false,
        |event| {
            if let Event::Match(hit, _) = event {
                found.push(hit.path);
            }
        },
    )
    .unwrap();
    assert_eq!(found.len(), 3);
}

#[test]
fn quality_ordering_covers_exact_stem_word_prefix_camelcase_substring_acronym_and_typo() {
    for (query, orig, expected) in [
        ("report", "report", Some(Quality::Exact)),
        ("report", "report.pdf", Some(Quality::ExactStem)),
        ("report", "report-2024-backup.zip", Some(Quality::Prefix)),
        ("report", "my-report.pdf", Some(Quality::WordPrefix)),
        ("report", "MyReport.pdf", Some(Quality::WordPrefix)),
        ("report", "preportable.txt", Some(Quality::Substring)),
        ("fb", "foo_bar.txt", Some(Quality::Acronym)),
        ("fb", "FooBar.txt", Some(Quality::Acronym)),
        ("fb", "foobar.txt", None),
        ("ft", "foo.txt", None),
        (
            "reprot",
            "report.pdf",
            Some(Quality::Typo {
                edits: 1,
                identifier: false,
            }),
        ),
    ] {
        let folded = fold::fold(orig);
        assert_eq!(
            Query::new(query).file_with_original(&folded, Some(orig)),
            expected,
            "{query} -> {orig}"
        );
    }

    for (query, orig, expected) in [
        ("bar", "FooBar", Some(Quality::WordPrefix)),
        ("bar", "foobar", Some(Quality::Substring)),
        ("vsc", "visual-studio-code", Some(Quality::Acronym)),
    ] {
        let folded = fold::fold(orig);
        assert_eq!(
            Query::new(query).name_with_original(&folded, Some(orig)),
            expected
        );
    }

    let huge = format!("f{}_b", "_x".repeat(80));
    assert_eq!(
        Query::new("fb").name_with_original(&huge, Some(&huge)),
        None
    );

    let tiers = [
        Quality::Exact,
        Quality::ExactStem,
        Quality::Prefix,
        Quality::WordPrefix,
        Quality::Substring,
        Quality::Acronym,
        Quality::Identifier,
        Quality::Typo {
            edits: 1,
            identifier: false,
        },
    ];
    assert!(tiers.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn unified_folding_and_root_anchored_slash_query() {
    for (orig, expected) in [
        ("Æble", "aeble"),
        ("Øl", "ol"),
        ("Cœur", "coeur"),
        ("Łódź", "lodz"),
        ("Việt", "viet"),
        ("CaféBar", "cafebar"),
    ] {
        assert_eq!(fold::fold(orig), expected, "{orig}");
        for query in [orig, expected] {
            assert_eq!(
                Query::new(query).name_with_original(expected, Some(orig)),
                Some(Quality::Exact)
            );
        }
    }

    for (orig, token) in [
        ("ÆbleKage", "kage"),
        ("CœurDore", "dore"),
        ("ViệtNam", "nam"),
        ("CaféBar", "bar"),
    ] {
        assert_eq!(
            Query::new(token).name_with_original(&fold::fold(orig), Some(orig)),
            Some(Quality::WordPrefix)
        );
    }

    let root_query = Query::new("/etc");
    assert!(root_query.has_parent());
    assert!(root_query.includes_parent(Path::new("/")));
    assert!(!root_query.includes_parent(Path::new("/home")));
    assert_eq!(
        root_query.app(&DesktopFields {
            name_folded: "etc",
            name_original: "Etc",
            id_folded: "etc",
            generic_folded: None,
            generic_original: None,
            keywords_folded: &[],
        }),
        None
    );
}
