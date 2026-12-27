use std::{cell::Cell, collections::BTreeSet, ffi::OsStr, fs, process::Command};

use stilra_desktop_entries::Locale;
use stilra_desktop_search::path_search::{Activity, TreeWalker};
use stilra_os_files::file_tree::Stage;

use super::{
    super::{cache::TreeCache, desktop},
    request, run_fresh,
};

#[test]
fn unified_folding_matches_nordic_ligatures_polish_and_vietnamese_in_files() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-fold-").unwrap();
    let root = fixture.path();
    let cases = [
        ("Æble.txt", "Æble", "aeble"),
        ("Øl.txt", "Øl", "ol"),
        ("Cœur.txt", "Cœur", "coeur"),
        ("Łódź.txt", "Łódź", "lodz"),
        ("Việt.txt", "Việt", "viet"),
    ];
    for (filename, _, _) in cases {
        fs::write(root.join(filename), b"ok").unwrap();
    }

    for (filename, exact_query, ascii_query) in cases {
        let expected = root.join(filename);
        for query in [exact_query, ascii_query] {
            let result = run_fresh(request(1, root, query, false), || false, |_| {}).unwrap();
            assert_eq!(result.rows.len(), 1, "{filename} via {query}");
            assert_eq!(result.rows[0].path, expected, "{filename} via {query}");
        }
    }
}

#[test]
fn desktop_read_cap_counts_invalid_and_oversized_attempts() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-desk-cap-").unwrap();
    let root = fixture.path();
    // Depth-0 invalid/oversized `.desktop` files are visited before depth-1 valid files in BFS.
    fs::write(root.join("broken.desktop"), b"not a desktop file").unwrap();
    let mut oversized = String::from("[Desktop Entry]\nType=Application\nName=TooBig\nComment=");
    oversized.push_str(&"x".repeat(desktop::MAX_DESKTOP_BYTES as usize + 1024));
    fs::write(root.join("oversized.desktop"), oversized).unwrap();

    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    fs::write(
        sub.join("valid.desktop"),
        "[Desktop Entry]\nType=Application\nName=HiddenBehindCap\nExec=true\n",
    )
    .unwrap();

    let mut cache = Some(TreeCache::new(root.to_path_buf(), false).with_desktop_limit(2));
    let result = request(1, root, "hiddenbehindcap", false)
        .run_with(
            &mut cache,
            &|_| Activity::default(),
            &|_| false,
            || false,
            |_| {},
        )
        .unwrap();
    assert_eq!(cache.as_ref().unwrap().desktop_reads(), 2);
    assert!(result.rows.is_empty());
}

#[test]
fn resumable_partial_bfs_walk_has_no_missing_or_duplicate_entries() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-resume-").unwrap();
    let root = fixture.path();
    let sub1 = root.join("sub1");
    let sub2 = root.join("sub2");
    fs::create_dir_all(&sub1).unwrap();
    fs::create_dir_all(&sub2).unwrap();

    let mut expected = BTreeSet::new();
    for index in 0..10 {
        for (dir, base) in [(root, 0), (sub1.as_path(), 10), (sub2.as_path(), 20)] {
            let file = dir.join(format!("item-{:02}.txt", base + index));
            fs::write(&file, b"data").unwrap();
            expected.insert(file);
        }
    }

    let mut cache = None;
    let checks = Cell::new(0_usize);
    let partial = request(1, root, "item", false).run_with(
        &mut cache,
        &|_| Activity::default(),
        &|_| false,
        || {
            let n = checks.get() + 1;
            checks.set(n);
            n >= 6
        },
        |_| {},
    );
    assert!(partial.is_none());
    assert!(!cache.as_ref().unwrap().is_complete());

    // Resume on the same partial cache with a refinement query and verify exact completeness.
    let completed = request(2, root, "item", false)
        .run_with(
            &mut cache,
            &|_| Activity::default(),
            &|_| false,
            || false,
            |_| {},
        )
        .unwrap();
    assert!(cache.as_ref().unwrap().is_complete());
    assert_eq!(completed.rows.len(), expected.len());
    let actual: BTreeSet<_> = completed.rows.into_iter().map(|row| row.path).collect();
    assert_eq!(actual, expected);
}

#[test]
fn fifo_desktop_entry_never_hangs_search_or_metadata_reader() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-fifo-").unwrap();
    let root = fixture.path();
    let fifo = root.join("trap.desktop");
    let status = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
    assert!(status.success(), "mkfifo failed");

    // Direct call simulates a TOCTOU swap from regular file to FIFO after readdir.
    let mut walker = TreeWalker::new([root.to_path_buf()], false);
    let dir = walker.next_dir().unwrap().unwrap();
    assert!(desktop::read_metadata(&dir, OsStr::new("trap.desktop"), &Locale::default()).is_none());

    // Full search walk over the folder also finishes without hanging.
    let result = run_fresh(request(1, root, "trap", false), || false, |_| {}).unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0].path, fifo);
}

#[test]
fn symlink_root_pointing_to_slash_never_descends_into_virtual_fs() {
    use std::os::unix::fs::symlink;

    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-root-link-").unwrap();
    let link = fixture.path().join("root-link");
    symlink("/", &link).unwrap();

    let mut walker = TreeWalker::new([link], false);
    let root_dir = walker.next_dir().unwrap().unwrap();
    for virtual_name in ["proc", "sys", "dev"] {
        walker.push_child(&root_dir, OsStr::new(virtual_name));
    }

    assert!(walker.next_dir().is_none());
}

#[test]
fn open_relative_nofollow_beyond_fd_budget_blocks_mid_walk_symlink_swap() {
    use std::os::unix::fs::symlink;
    use stilra_desktop_search::path_search::EntryKind;

    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-nofollow-").unwrap();
    let root = fixture.path().join("root");
    let outside = fixture.path().join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("escaped.txt"), b"escape").unwrap();

    // Exceed MAX_BUFFERED_PARENTS (64) so tail directories drop parent FDs and open via root FD.
    let count = 76;
    for index in 0..count {
        let inner = root.join(format!("d-{index:03}/inner"));
        fs::create_dir_all(&inner).unwrap();
        fs::write(inner.join("intact.txt"), b"ok").unwrap();
    }

    let mut walker = TreeWalker::new([root.clone()], false);
    let mut root_dir = walker.next_dir().unwrap().unwrap();
    let mut enqueued = Vec::new();
    while let Some(entry) = root_dir.next_entry() {
        if let Ok(Some((name, EntryKind::Directory))) = entry {
            walker.push_child(&root_dir, &name);
            enqueued.push(name);
        }
    }

    assert_eq!(enqueued.len(), count);
    let swapped_leaf = root.join(&enqueued[68]);
    let swapped_nested = root.join(&enqueued[70]).join("inner");
    let intact_nested = root.join(&enqueued[72]).join("inner");
    fs::rename(&swapped_leaf, fixture.path().join("moved-leaf")).unwrap();
    symlink(&outside, &swapped_leaf).unwrap();
    fs::rename(&swapped_nested, fixture.path().join("moved-nested")).unwrap();
    symlink(&outside, &swapped_nested).unwrap();

    let (mut saw_escaped, mut saw_intact, mut unreadable) = (false, false, Vec::new());
    while let Some(step) = walker.next_dir() {
        let Ok(mut dir) = step else {
            unreadable.push(step.err().unwrap().0);
            continue;
        };

        while let Some(Ok(Some((name, kind)))) = dir.next_entry() {
            if kind == EntryKind::Directory {
                walker.push_child(&dir, &name);
            }

            saw_escaped |= name == OsStr::new("escaped.txt");
            saw_intact |= dir.path() == intact_nested && name == OsStr::new("intact.txt");
        }
    }

    assert!(!saw_escaped);
    assert!(saw_intact);
    assert!(unreadable.contains(&swapped_leaf));
}

#[test]
fn segment_aware_parent_queries_accents_and_concise_tie_breaker() {
    use std::path::PathBuf;
    use stilra_desktop_search::path_search::{self, Event, Normalization, Policy, fold_text};

    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-segments-").unwrap();
    let root = fixture.path().join("workspace");
    let doc = root.join("documents/2026");
    let app = root.join("src/main/app");
    fs::create_dir_all(&doc).unwrap();
    fs::create_dir_all(&app).unwrap();
    for file in [
        doc.join("report.pdf"),
        doc.join("report-2026-final-backup.pdf"),
        doc.join("report-short.pdf"),
        doc.join("Café.txt"),
        doc.join("résumé.pdf"),
        app.join("search.rs"),
    ] {
        fs::write(file, b"").unwrap();
    }

    let run = |text: &str| {
        let mut hits = Vec::new();
        let policy = Policy {
            hidden: false,
            normalization: Normalization::Fold(fold_text),
            activity: None,
        };
        path_search::scan(
            [root.clone()],
            text,
            policy,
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
    assert_eq!(run("documents/"), [PathBuf::from("documents")]);
}
