use std::{
    collections::HashMap,
    ffi::CString,
    fs,
    os::{
        fd::AsFd,
        unix::fs::{PermissionsExt, symlink},
    },
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc},
    time::Duration,
};

use stilra_sys::stat_at::walk::{open_dir_path, stat_open_walk};

use super::{
    FolderSizePool, FolderSizeReply, FolderSizeRequest,
    job::ScanJob,
    measure,
    open::{OpenOutcome, open_deferred},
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

    for d in 0..80 {
        let sub = large.join(format!("d{d:03}/leaf"));
        fs::create_dir_all(&sub).unwrap();

        for f in 0..25 {
            fs::write(sub.join(format!("f{f:02}")), [1u8; 8]).unwrap();
        }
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
    let pool = FolderSizePool::start(move |reply| {
        let _ = tx.send(reply);
    })
    .unwrap();

    // Submit the large folder FIRST (slot 0), then the 8 small folders.
    pool.submit(FolderSizeRequest {
        generation: 7,
        id: 0,
        path: large,
        stop: Arc::new(AtomicBool::new(false)),
    });

    for (idx, dir) in smalls.iter().enumerate() {
        pool.submit(FolderSizeRequest {
            generation: 7,
            id: (idx + 1) as u32,
            path: dir.clone(),
            stop: Arc::new(AtomicBool::new(false)),
        });
    }

    let mut order = Vec::new();
    let mut results = HashMap::new();
    let mut small0_subtrees = Vec::new();

    for _ in 0..9 {
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reply.generation, 7);
        assert!(reply.modified.is_some());
        order.push(reply.id);

        if reply.id == 1 {
            small0_subtrees = reply.subtrees;
        }

        results.insert(reply.id, reply.bytes);
    }

    // At least one small folder must complete before the huge folder in slot 0.
    let large_pos = order.iter().position(|&id| id == 0).unwrap();
    assert!(
        large_pos > 0,
        "large folder blocked all small folders: completion order {order:?}"
    );
    assert_eq!(results[&0], Some(80 * 25 * 8));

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
    });
    let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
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
    });
    let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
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

#[test]
fn stepwise_open_deferred_rejects_intermediate_symlink_component() {
    let root = temp_root("stepwise-symlink");
    let real_target = root.join("target/leaf");
    fs::create_dir_all(&real_target).unwrap();
    symlink(root.join("target"), root.join("link")).unwrap();

    let job = ScanJob::new(0, 0, root.clone(), false);
    let root_fd = open_dir_path(&root).unwrap();
    let root_stat = stat_open_walk(root_fd.as_fd()).unwrap();
    job.set_root(root_fd, root_stat.dev, None);

    let via_real = open_deferred(
        &job,
        &[
            CString::new("target").unwrap(),
            CString::new("leaf").unwrap(),
        ],
    );
    assert!(matches!(via_real, OpenOutcome::Opened(_)));

    // Swapping an intermediate component to a symlink must fail closed.
    let via_link = open_deferred(
        &job,
        &[CString::new("link").unwrap(), CString::new("leaf").unwrap()],
    );
    assert!(matches!(via_link, OpenOutcome::Failed));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn pool_skips_reply_when_cancelled_and_handles_deep_tree() {
    let root = temp_root("pool-deep");
    let mut deep = root.clone();

    for depth in 0..24 {
        deep = deep.join(format!("l{depth}"));
    }

    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("bottom"), [5u8; 33]).unwrap();

    let (tx, rx) = mpsc::channel::<FolderSizeReply>();
    let pool = FolderSizePool::start(move |reply| {
        let _ = tx.send(reply);
    })
    .unwrap();

    pool.submit(FolderSizeRequest {
        generation: 1,
        id: 10,
        path: root.clone(),
        stop: Arc::new(AtomicBool::new(true)),
    });
    pool.submit(FolderSizeRequest {
        generation: 2,
        id: 11,
        path: root.clone(),
        stop: Arc::new(AtomicBool::new(false)),
    });

    let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(reply.generation, 2);
    assert_eq!(reply.id, 11);
    assert_eq!(reply.bytes, Some(33));
    assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());

    drop(pool);
    let _ = fs::remove_dir_all(&root);
}
