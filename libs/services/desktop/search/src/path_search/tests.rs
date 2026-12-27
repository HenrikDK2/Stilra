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
    let query = Query::new("report");
    assert_eq!(
        query.file_with_original("report", Some("report")),
        Some(Quality::Exact)
    );
    assert_eq!(
        query.file_with_original("report.pdf", Some("report.pdf")),
        Some(Quality::ExactStem)
    );
    assert_eq!(
        query.file_with_original("report-2024-backup.zip", Some("report-2024-backup.zip")),
        Some(Quality::Prefix)
    );
    assert_eq!(
        query.file_with_original("my-report.pdf", Some("my-report.pdf")),
        Some(Quality::WordPrefix)
    );
    assert_eq!(
        query.file_with_original("myreport.pdf", Some("MyReport.pdf")),
        Some(Quality::WordPrefix)
    );
    assert_eq!(
        query.file_with_original("preportable.txt", Some("preportable.txt")),
        Some(Quality::Substring)
    );

    let bar = Query::new("bar");
    assert_eq!(
        bar.name_with_original("foobar", Some("FooBar")),
        Some(Quality::WordPrefix)
    );
    assert_eq!(
        bar.name_with_original("foobar", Some("foobar")),
        Some(Quality::Substring)
    );

    let fb = Query::new("fb");
    assert_eq!(
        fb.file_with_original("foo_bar.txt", Some("foo_bar.txt")),
        Some(Quality::Acronym)
    );
    assert_eq!(
        fb.file_with_original("foobar.txt", Some("FooBar.txt")),
        Some(Quality::Acronym)
    );
    assert_eq!(
        fb.file_with_original("foobar.txt", Some("foobar.txt")),
        None
    );
    // Extension initial alone does not form a spurious acronym.
    assert_eq!(
        Query::new("ft").file_with_original("foo.txt", Some("foo.txt")),
        None
    );

    let vsc = Query::new("vsc");
    assert_eq!(
        vsc.name_with_original("visual-studio-code", Some("visual-studio-code")),
        Some(Quality::Acronym)
    );
    // Huge scattered string is rejected by acronym bounds.
    let huge = format!("f{}_b", "_x".repeat(80));
    assert_eq!(fb.name_with_original(&huge, Some(&huge)), None);

    // Typo still matches and ranks behind Acronym and Identifier.
    let typo = Query::new("reprot");
    assert_eq!(
        typo.file_with_original("report.pdf", Some("report.pdf")),
        Some(Quality::Typo {
            edits: 1,
            identifier: false,
        })
    );
    assert!(Quality::Exact < Quality::ExactStem);
    assert!(Quality::ExactStem < Quality::Prefix);
    assert!(Quality::Prefix < Quality::WordPrefix);
    assert!(Quality::WordPrefix < Quality::Substring);
    assert!(Quality::Substring < Quality::Acronym);
    assert!(Quality::Acronym < Quality::Identifier);
    assert!(
        Quality::Identifier
            < Quality::Typo {
                edits: 1,
                identifier: false,
            }
    );
}

#[test]
fn segment_aware_parent_queries_accents_and_concise_tie_breaker() {
    let sandbox = Sandbox::new("path-search-segments");
    let root = sandbox.create_dir("workspace");
    let doc = sandbox.create_dir("workspace/documents/2026");
    let app = sandbox.create_dir("workspace/src/main/app");
    fs::write(doc.join("report.pdf"), b"").unwrap();
    fs::write(doc.join("report-2026-final-backup.pdf"), b"").unwrap();
    fs::write(doc.join("report-short.pdf"), b"").unwrap();
    fs::write(doc.join("Café.txt"), b"").unwrap();
    fs::write(doc.join("résumé.pdf"), b"").unwrap();
    fs::write(app.join("search.rs"), b"").unwrap();

    let run = |text: &str| {
        let mut hits = Vec::new();
        scan(
            [root.clone()],
            text,
            visible(),
            || false,
            |event| {
                if let Event::Match(hit, _) = event {
                    hits.push(hit);
                }
            },
        )
        .unwrap();
        hits.sort_unstable();
        hits.into_iter()
            .map(|hit| hit.path.strip_prefix(&root).unwrap().to_owned())
            .collect::<Vec<_>>()
    };

    assert_eq!(
        run("doc/rep"),
        [
            "documents/2026/report.pdf",
            "documents/2026/report-short.pdf",
            "documents/2026/report-2026-final-backup.pdf",
        ]
        .map(PathBuf::from)
    );
    assert_eq!(
        run("src/app/sea"),
        [PathBuf::from("src/main/app/search.rs")]
    );
    assert_eq!(run("cafe"), [PathBuf::from("documents/2026/Café.txt")]);
    assert_eq!(run("resume"), [PathBuf::from("documents/2026/résumé.pdf")]);
    // Trailing slash matches the directory itself.
    assert_eq!(run("documents/"), [PathBuf::from("documents")]);
}
