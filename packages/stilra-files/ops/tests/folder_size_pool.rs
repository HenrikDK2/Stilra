//! Progressive progress and background lookahead pool integration tests.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc},
    time::Duration,
};

use files_ops::folder_size::{
    FolderSizePool, FolderSizePriority, FolderSizeReply, FolderSizeRequest,
};

fn temp_root(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "stilra-folder-size-pool-{label}-{}-{}",
        std::process::id(),
        stilra_sys::time::monotonic_ns()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn progressive_updates_emit_interim_totals_without_tainting_or_caching_subtrees() {
    let root = temp_root("progressive");

    for d in 0..24 {
        let sub = root.join(format!("dir-{d:02}"));
        fs::create_dir_all(&sub).unwrap();
        for f in 0..10 {
            fs::write(sub.join(format!("f{f:02}")), [1u8; 10]).unwrap();
        }
    }

    let (tx, rx) = mpsc::channel::<FolderSizeReply>();
    // Use a 1ns interval so interim progress triggers deterministically on this small fixture.
    let pool = FolderSizePool::start_with_progress_interval(1, move |reply| {
        let _ = tx.send(reply);
    })
    .unwrap();

    pool.submit(FolderSizeRequest {
        generation: 5,
        id: 42,
        path: root.clone(),
        stop: Arc::new(AtomicBool::new(false)),
        priority: FolderSizePriority::Foreground,
    });

    let mut interims = Vec::new();
    let final_reply = loop {
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reply.generation, 5);
        assert_eq!(reply.id, 42);
        if reply.is_final {
            break reply;
        }

        assert!(reply.modified.is_none());
        assert!(reply.subtrees.is_empty());
        interims.push(reply.bytes.unwrap());
    };

    drop(pool);
    let _ = fs::remove_dir_all(&root);

    let expected = 24 * 10 * 10;
    assert!(!interims.is_empty(), "expected at least one interim update");
    assert!(interims.iter().all(|&b| b > 0 && b <= expected));
    assert_eq!(final_reply.bytes, Some(expected));
    assert!(final_reply.modified.is_some());
    assert_eq!(final_reply.subtrees.len(), 24);
    assert!(
        final_reply
            .subtrees
            .iter()
            .all(|(_, bytes, mtime)| *bytes == 100 && mtime.is_some())
    );
}

#[test]
fn background_priority_emits_no_interim_progress_and_cancels_immediately() {
    let root = temp_root("background");
    let warm = root.join("warm");
    let cancelled = root.join("cancelled");

    for parent in [&warm, &cancelled] {
        for d in 0..16 {
            let sub = parent.join(format!("d{d:02}"));
            fs::create_dir_all(&sub).unwrap();
            fs::write(sub.join("item"), [2u8; 32]).unwrap();
        }
    }

    let (tx, rx) = mpsc::channel::<FolderSizeReply>();
    let pool = FolderSizePool::start_with_progress_interval(1, move |reply| {
        let _ = tx.send(reply);
    })
    .unwrap();

    pool.submit(FolderSizeRequest {
        generation: 9,
        id: 1,
        path: cancelled,
        stop: Arc::new(AtomicBool::new(true)),
        priority: FolderSizePriority::Background,
    });
    pool.submit(FolderSizeRequest {
        generation: 9,
        id: 2,
        path: warm,
        stop: Arc::new(AtomicBool::new(false)),
        priority: FolderSizePriority::Background,
    });

    let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(reply.is_final, "background lookahead must not emit interim");
    assert_eq!(reply.id, 2);
    assert_eq!(reply.bytes, Some(16 * 32));
    assert_eq!(reply.subtrees.len(), 16);
    assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());

    drop(pool);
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
        priority: FolderSizePriority::Foreground,
    });
    pool.submit(FolderSizeRequest {
        generation: 2,
        id: 11,
        path: root.clone(),
        stop: Arc::new(AtomicBool::new(false)),
        priority: FolderSizePriority::Foreground,
    });

    let reply = loop {
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reply.generation, 2);
        assert_eq!(reply.id, 11);
        if reply.is_final {
            break reply;
        }
    };

    assert_eq!(reply.bytes, Some(33));
    assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());

    drop(pool);
    let _ = fs::remove_dir_all(&root);
}
