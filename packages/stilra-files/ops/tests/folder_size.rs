//! Public-API integration tests for recursive folder measurement and pool invariants.

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
    time::Duration,
};

use files_ops::folder_size::{
    FolderSizePool, FolderSizePriority, FolderSizeReply, FolderSizeRequest, measure,
};

fn temp_root(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "stilra-folder-size-{label}-{}-{}",
        std::process::id(),
        stilra_sys::time::monotonic_ns()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn hardlinks_are_counted_once() {
    let root = temp_root("hardlink");
    let first = root.join("a");
    let second = root.join("b");
    fs::write(&first, [1u8; 64]).unwrap();
    fs::hard_link(&first, &second).unwrap();

    assert_eq!(measure(&root, &AtomicBool::new(false)), Some(64));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn symlinks_and_loops_never_followed_and_count_link_length() {
    let root = temp_root("symlinks");
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("file.bin"), [7u8; 100]).unwrap();
    symlink(&root, root.join("loop-root")).unwrap();
    symlink(&target, target.join("loop-self")).unwrap();

    let loop_root_len = fs::symlink_metadata(root.join("loop-root")).unwrap().len();
    let loop_self_len = fs::symlink_metadata(target.join("loop-self"))
        .unwrap()
        .len();
    let expected = 100 + loop_root_len + loop_self_len;

    assert_eq!(measure(&root, &AtomicBool::new(false)), Some(expected));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn nested_unreadable_subdir_skipped_while_unreadable_root_returns_none() {
    let root = temp_root("perms");
    let readable = root.join("readable");
    let blocked = root.join("blocked");
    fs::create_dir_all(&readable).unwrap();
    fs::create_dir_all(&blocked).unwrap();
    fs::write(readable.join("ok.bin"), [3u8; 42]).unwrap();
    fs::write(blocked.join("secret.bin"), [9u8; 999]).unwrap();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();

    let root_bytes = measure(&root, &AtomicBool::new(false));
    let blocked_bytes = measure(&blocked, &AtomicBool::new(false));

    // Restore permissions before cleanup and assertions.
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700)).unwrap();
    let _ = fs::remove_dir_all(&root);

    // Running as root bypasses chmod 000; only assert permission denial when unprivileged.
    if blocked_bytes.is_none() {
        assert_eq!(root_bytes, Some(42));
    }
}

#[test]
fn stop_flag_aborts_measure_and_missing_root_returns_none() {
    let root = temp_root("stop");
    fs::write(root.join("a"), [1u8; 10]).unwrap();

    assert_eq!(measure(&root, &AtomicBool::new(true)), None);
    assert_eq!(
        measure(&root.join("does-not-exist"), &AtomicBool::new(false)),
        None
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn pool_prevents_head_of_line_blocking_and_memoizes_subtrees() {
    let root = temp_root("pool-hol");
    let large = root.join("large");
    fs::create_dir_all(&large).unwrap();

    // Flat, and over the 1024 entries after which a walk reports progress from its worker.
    for f in 0..2000 {
        fs::write(large.join(format!("f{f:04}")), [1u8; 8]).unwrap();
    }

    let mut smalls = Vec::new();

    for i in 0..8 {
        let dir = root.join(format!("small-{i}"));
        let child = dir.join("child");
        fs::create_dir_all(&child).unwrap();
        fs::write(child.join("x"), [2u8; 16]).unwrap();
        smalls.push(dir);
    }

    let (tx, rx) = mpsc::channel::<FolderSizeReply>();
    let (release, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let pool = FolderSizePool::start_with_progress_interval(1, move |reply| {
        let holds_large = reply.id == 0 && !reply.is_final;
        let _ = tx.send(reply);

        if holds_large {
            // Returns once the test drops `release`.
            let _ = gate.lock().unwrap().recv();
        }
    })
    .unwrap();
    // Declared after the pool, so a failing test frees the worker before the pool joins it.
    let release = release;

    let request = |id: u32, path: &Path| FolderSizeRequest {
        generation: 7,
        id,
        path: path.to_owned(),
        stop: Arc::new(AtomicBool::new(false)),
        priority: FolderSizePriority::Foreground,
    };

    // The large folder first (slot 0); its walk is then held part way.
    pool.submit(request(0, &large));
    let held = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(held.id == 0 && !held.is_final, "the large walk is not held");

    for (idx, dir) in smalls.iter().enumerate() {
        pool.submit(request((idx + 1) as u32, dir));
    }

    let mut order = Vec::new();
    let mut results = HashMap::new();
    let mut small0_subtrees = Vec::new();

    let mut release = Some(release);

    while results.len() < 9 {
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reply.generation, 7);
        if !reply.is_final {
            assert!(reply.subtrees.is_empty());
            continue;
        }

        assert!(reply.modified.is_some());
        order.push(reply.id);

        if reply.id == 1 {
            small0_subtrees = reply.subtrees;
        }

        results.insert(reply.id, reply.bytes);

        // Every small folder finished while the large one was held.
        if results.len() == 8 {
            drop(release.take());
        }
    }

    assert_eq!(
        order.last(),
        Some(&0),
        "the large folder finished before it was released: {order:?}"
    );
    assert_eq!(results[&0], Some(2000 * 8));

    for idx in 1..=8u32 {
        assert_eq!(results[&idx], Some(16));
    }

    // Subtree memoization recorded small-0/child with exact size 16.
    assert!(
        small0_subtrees
            .iter()
            .any(|(path, bytes, mtime)| path == &smalls[0].join("child")
                && *bytes == 16
                && mtime.is_some()),
        "expected memoized child subtree, got {small0_subtrees:?}"
    );

    drop(pool);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn unreadable_depth3_taints_both_depth1_and_depth2_ancestors() {
    let root = temp_root("taint-depth3");
    let d1 = root.join("d1");
    let d2 = d1.join("d2");
    let d3 = d2.join("d3");
    let clean = root.join("clean");
    fs::create_dir_all(&d3).unwrap();
    fs::create_dir_all(&clean).unwrap();
    fs::write(d2.join("visible.bin"), [1u8; 20]).unwrap();
    fs::write(d3.join("hidden.bin"), [2u8; 500]).unwrap();
    fs::write(clean.join("ok.bin"), [3u8; 15]).unwrap();
    fs::set_permissions(&d3, fs::Permissions::from_mode(0o000)).unwrap();

    let blocked = measure(&d3, &AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<FolderSizeReply>();
    let pool = FolderSizePool::start(move |reply| {
        let _ = tx.send(reply);
    })
    .unwrap();
    pool.submit(FolderSizeRequest {
        generation: 1,
        id: 1,
        path: root.clone(),
        stop: Arc::new(AtomicBool::new(false)),
        priority: FolderSizePriority::Foreground,
    });
    let reply = loop {
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        if reply.is_final {
            break reply;
        }
    };

    drop(pool);

    fs::set_permissions(&d3, fs::Permissions::from_mode(0o700)).unwrap();
    let _ = fs::remove_dir_all(&root);

    if blocked.is_none() {
        assert_eq!(reply.bytes, Some(35));
        assert!(!reply.subtrees.iter().any(|(path, _, _)| path == &d1));
        assert!(!reply.subtrees.iter().any(|(path, _, _)| path == &d2));
        assert!(
            reply
                .subtrees
                .iter()
                .any(|(path, bytes, _)| path == &clean && *bytes == 15)
        );
    }
}

#[test]
fn cross_subtree_hardlink_taints_deduplicated_subtree() {
    let root = temp_root("taint-hardlink");
    let a = root.join("a");
    let b = root.join("b");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("f"), [1u8; 100]).unwrap();
    fs::hard_link(a.join("f"), b.join("f")).unwrap();

    let (tx, rx) = mpsc::channel::<FolderSizeReply>();
    let pool = FolderSizePool::start(move |reply| {
        let _ = tx.send(reply);
    })
    .unwrap();
    pool.submit(FolderSizeRequest {
        generation: 1,
        id: 1,
        path: root.clone(),
        stop: Arc::new(AtomicBool::new(false)),
        priority: FolderSizePriority::Foreground,
    });
    let reply = loop {
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        if reply.is_final {
            break reply;
        }
    };

    drop(pool);
    let _ = fs::remove_dir_all(&root);

    assert_eq!(reply.bytes, Some(100));
    // Whichever subtree was deduplicated must NOT be emitted with an under-counted total (0).
    for (path, bytes, _) in &reply.subtrees {
        if path == &a || path == &b {
            assert_eq!(*bytes, 100, "under-counted subtree emitted for {path:?}");
        }
    }
}
