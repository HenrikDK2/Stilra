#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{
    ffi::OsStr,
    fs,
    os::{
        fd::AsFd,
        unix::{
            ffi::OsStrExt,
            fs::{PermissionsExt, symlink},
        },
    },
    path::Path,
    time::Duration,
};

use stilra_app_runtime::Completions;
use stilra_os_files::file_tree::Stage;
use stilra_sys::event::wait_readable;

use super::*;

mod hardening;
mod session;

pub(super) fn request(token: u64, root: &Path, query: &str, hidden: bool) -> SearchRequest {
    SearchRequest {
        token,
        root: root.into(),
        query: query.into(),
        hidden,
        publish_first: true,
        refresh: false,
    }
}

pub(super) fn run_fresh(
    req: SearchRequest,
    cancelled: impl FnMut() -> bool,
    report: impl FnMut(SearchUpdate),
) -> Option<SearchUpdate> {
    let mut cache = None;
    req.run_with(
        &mut cache,
        &|_| Activity::default(),
        &|_| false,
        cancelled,
        report,
    )
}

#[test]
fn files_search_retains_all_native_rows_and_respects_the_root_and_hidden_policy() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-search-").unwrap();
    let root = fixture.path().join("chosen");
    let deep = root.join("work/a/b/c");
    fs::create_dir_all(&deep).unwrap();
    for index in 0..12 {
        let folder = deep.join(index.to_string());
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("café-report"), index.to_string()).unwrap();
    }

    for (name, body) in [(b"report\xff".as_slice(), "one"), (b"report\xfe", "two")] {
        fs::write(deep.join(OsStr::from_bytes(name)), body).unwrap();
    }

    fs::create_dir_all(root.join(".hidden")).unwrap();
    fs::write(root.join(".hidden/cafe\u{301}-report"), b"hidden ancestor").unwrap();
    fs::write(root.join(".café-report"), b"hidden entry").unwrap();
    fs::write(fixture.path().join("report"), b"outside root").unwrap();
    symlink(&root, deep.join("report-cycle")).unwrap();

    let locked = root.join("restricted");
    fs::create_dir(&locked).unwrap();
    let permissions = fs::metadata(&locked).unwrap().permissions();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let unreadable = usize::from(fs::read_dir(&locked).is_err());
    let mut first = None;
    let visible = run_fresh(
        request(1, &root, "report", false),
        || false,
        |update| {
            if first.is_none() {
                first = Some(update);
            }
        },
    )
    .unwrap();

    fs::set_permissions(&locked, permissions).unwrap();
    assert_eq!(visible.unreadable, unreadable);
    assert_eq!(visible.rows.len(), 15);
    assert_eq!(
        visible
            .rows
            .iter()
            .filter(|row| row.kind == Kind::Link)
            .count(),
        1
    );
    let native: Vec<_> = visible
        .rows
        .iter()
        .filter(|row| row.path.to_string_lossy().ends_with("report\u{fffd}"))
        .collect();
    assert_eq!(native.len(), 2);
    assert_ne!(native[0].path, native[1].path);
    assert!(native[0].path.as_os_str().as_bytes() < native[1].path.as_os_str().as_bytes());

    let first = first.unwrap();
    assert!(first.scanning && !first.rows.is_empty());
    assert!(
        visible
            .rows
            .iter()
            .any(|row| row.path == first.rows[0].path)
    );
    let accented = run_fresh(request(2, &root, "REPORT CAFÉ", true), || false, |_| {}).unwrap();
    assert_eq!(accented.rows.len(), 14);
    assert!(
        accented
            .rows
            .iter()
            .any(|row| row.path == root.join(".hidden/cafe\u{301}-report"))
    );
    assert!(
        accented
            .rows
            .iter()
            .any(|row| row.path == root.join(".café-report"))
    );
}

#[test]
fn files_matching_orders_exact_prefix_and_substring_and_supports_typo_and_parent_queries() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-rank-").unwrap();
    let root = fixture.path();
    for path in ["a/report", "a/report-april", "a/april-report", "b/report"] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"example").unwrap();
    }

    let ask = |query| {
        run_fresh(request(1, root, query, false), || false, |_| {})
            .unwrap()
            .rows
            .into_iter()
            .map(|row| row.path.strip_prefix(root).unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ask("report"),
        ["a/report", "b/report", "a/report-april", "a/april-report"].map(PathBuf::from)
    );
    assert_eq!(ask("b/reprot"), [PathBuf::from("b/report")]);
    assert_eq!(
        ask("a/april report"),
        ["a/april-report", "a/report-april"].map(PathBuf::from)
    );
}

#[test]
fn newest_request_replaces_pending_work_and_cancellation_drops_the_reply() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-latest-").unwrap();
    let root = fixture.path();
    fs::write(root.join("alpha"), b"").unwrap();
    fs::write(root.join("beta"), b"").unwrap();
    let results = Completions::new(8).unwrap();
    let lane = SearchLane::new(&results.workers()).unwrap();
    lane.start(request(1, root, "alpha", false)).unwrap();
    lane.start(request(2, root, "beta", false)).unwrap();

    let mut finished = false;
    while !finished {
        assert!(wait_readable(results.as_fd(), Duration::from_secs(5)).unwrap());
        results
            .drain(|reply| {
                if let Reply::Search(Some(update)) = reply
                    && update.token == 2
                {
                    assert_eq!(update.rows.len(), 1);
                    assert_eq!(update.rows[0].path, root.join("beta"));
                    finished |= !update.scanning;
                }
            })
            .unwrap();
    }

    lane.cancel();
    assert_eq!(lane.pending.token.load(Ordering::Acquire), 0);
    assert!(lane.pending.cache.lock().unwrap().is_none());
    assert!(
        run_fresh(
            request(3, root, "alpha", false),
            || true,
            |_| { panic!("cancelled") }
        )
        .is_none()
    );
}
