//! Exercise both applications' search workers on the same physical tree.
//! Seek indexes a private synthetic home. Files sees the tree outside its home.
use files_ops::lanes::{Lanes, Reply, SearchRequest};
use std::{
    env,
    ffi::OsStr,
    fs,
    os::{
        fd::AsFd,
        unix::{
            ffi::OsStrExt,
            fs::{PermissionsExt, symlink},
        },
    },
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use stilra_desktop_search::search::{Search, file_index_current};
use stilra_os_files::file_tree::Stage;
use stilra_sys::{event::wait_readable, inotify::DirectoryWatch, opt::with_opt};

const LIMIT: Duration = Duration::from_secs(30);
const QUERY: &str = "sequoia";

fn seed(tree: &Path) {
    let settled = SystemTime::now() - Duration::from_secs(60);
    let touch = |path| fs::File::open(path).unwrap().set_modified(settled).unwrap();

    for group in 0..64 {
        let directory = tree.join(format!("group-{group:02}"));
        let deep = directory.join("nested");
        fs::create_dir_all(&deep).unwrap();

        for number in 0..256 {
            fs::File::create(deep.join(format!("report-{number:03}"))).unwrap();
        }

        if group % 4 == 0 {
            fs::write(deep.join(QUERY), b"duplicate").unwrap();
        }

        touch(deep);
        touch(directory);
    }

    for name in [b"sequoia-\xff", b"sequoia-\xfe"] {
        fs::write(tree.join(OsStr::from_bytes(name)), b"native").unwrap();
    }

    fs::create_dir(tree.join(".hidden")).unwrap();
    fs::write(tree.join(".hidden/sequoia"), b"hidden").unwrap();
    fs::create_dir(tree.join("restricted")).unwrap();
    symlink(tree, tree.join("cycle")).unwrap();
    touch(tree.to_owned());
}

#[test]
fn search_workers_keep_distinct_limits_on_one_tree() {
    if let Some(tree) = env::var_os("SEARCH_COMPARISON_ROOT") {
        let tree = Path::new(&tree);

        if env::var_os("HOME").as_deref() == Some(tree.as_os_str()) {
            with_opt("launcher-index-cache", true, seek);
        } else {
            files(tree);
        }

        eprintln!("comparison complete");
        return;
    }

    let stage = Stage::with_prefix(&env::temp_dir(), ".search-workers-").unwrap();
    let tree = stage.path().join("tree");
    seed(&tree);
    let home = stage.path().join("home");
    fs::create_dir(&home).unwrap();
    fs::write(home.join(QUERY), b"outside Files root").unwrap();

    let restricted = tree.join("restricted");
    fs::set_permissions(&restricted, fs::Permissions::from_mode(0o000)).unwrap();

    for selected_home in [&tree, &home] {
        let child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "search_workers_keep_distinct_limits_on_one_tree",
                "--nocapture",
            ])
            .env_clear()
            .env("SEARCH_COMPARISON_ROOT", &tree)
            .env("HOME", selected_home)
            .env("XDG_CACHE_HOME", stage.path().join("cache"))
            .env("XDG_DATA_HOME", stage.path().join("data"))
            .env("XDG_DATA_DIRS", stage.path().join("data"))
            .env("XDG_STATE_HOME", stage.path().join("state"))
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&child.stderr);
        eprint!("{log}");
        assert!(
            child.status.success() && log.contains("comparison complete"),
            "{log}"
        );
    }

    fs::set_permissions(&restricted, fs::Permissions::from_mode(0o700)).unwrap();
}

fn seek() {
    let cache = PathBuf::from(env::var_os("XDG_CACHE_HOME").unwrap()).join("stilra-desktop");
    fs::create_dir_all(&cache).unwrap();
    let watch = DirectoryWatch::new(std::slice::from_ref(&cache)).unwrap();
    assert!(!file_index_current());
    let cold = Search::start(8).unwrap();
    let expected = seek_query(&cold, "fresh", QUERY);
    assert_eq!(expected.len(), 8);
    assert!(expected.iter().all(|path| path.ends_with(QUERY)));
    drop(cold);

    let started = Instant::now();
    while !cache.join("files").is_file() || !cache.join("applications").is_file() {
        let remaining = LIMIT.saturating_sub(started.elapsed());
        assert!(!remaining.is_zero() && wait_readable(watch.as_fd(), remaining).unwrap());
        watch.drain(|_| {}).unwrap();
    }

    assert!(file_index_current());
    let warm = Search::start(8).unwrap();
    assert_eq!(seek_query(&warm, "persisted", QUERY), expected);
    assert_eq!(seek_query(&warm, "repeat", QUERY), expected);
    warm.query("report");
    assert_eq!(seek_query(&warm, "replacement", QUERY), expected);
}

fn seek_query(worker: &Search, label: &str, query: &str) -> Vec<PathBuf> {
    let start = Instant::now();
    let generation = worker.query(query);
    let dispatch = start.elapsed();
    let mut first = None;

    loop {
        let remaining = LIMIT.saturating_sub(start.elapsed());
        assert!(!remaining.is_zero() && wait_readable(worker.as_fd(), remaining).unwrap());

        if let Some(reply) = worker.take()
            && reply.generation == generation
        {
            if !reply.files.is_empty() {
                first.get_or_insert_with(|| start.elapsed());
            }

            if !reply.scanning {
                let elapsed = start.elapsed();
                eprintln!(
                    "Seek {label}: submit={dispatch:?} first={:?} complete={elapsed:?}",
                    first.unwrap()
                );
                return reply.files.iter().map(|hit| hit.path.clone()).collect();
            }
        }
    }
}

fn files(tree: &Path) {
    let watch = Arc::new(DirectoryWatch::new(&[]).unwrap());
    let (mut lanes, replies) = Lanes::new(watch).unwrap();
    let request = |token, text: &str| SearchRequest {
        token,
        query: text.into(),
        root: tree.into(),
        hidden: false,
        publish_first: true,
        refresh: false,
    };
    let mut expected = Vec::new();
    let unreadable = usize::from(fs::read_dir(tree.join("restricted")).is_err());

    for (token, label) in [(1, "fresh"), (2, "repeat"), (4, "replacement")] {
        if token == 4 {
            lanes.search(request(3, "report")).unwrap();
        }

        let start = Instant::now();
        lanes.search(request(token, QUERY)).unwrap();
        let dispatch = start.elapsed();
        let mut first = None;
        let mut result = None;

        while result.is_none() {
            let remaining = LIMIT.saturating_sub(start.elapsed());
            assert!(!remaining.is_zero() && wait_readable(replies.as_fd(), remaining).unwrap());
            replies
                .drain(|reply| {
                    if let Reply::Search(Some(update)) = reply
                        && update.token == token
                    {
                        if !update.rows.is_empty() {
                            first.get_or_insert_with(|| start.elapsed());
                        }

                        if !update.scanning {
                            assert_eq!(update.unreadable, unreadable);
                            result = Some(update.rows);
                        }
                    }
                })
                .unwrap();
        }

        let elapsed = start.elapsed();
        eprintln!(
            "Files {label}: submit={dispatch:?} first={:?} complete={elapsed:?}",
            first.unwrap()
        );
        let paths: Vec<_> = result.unwrap().into_iter().map(|row| row.path).collect();
        assert_eq!(paths.len(), 18);
        assert!(paths.iter().all(|path| path.starts_with(tree)));
        assert_eq!(
            paths
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            18
        );

        for native in [b"sequoia-\xff", b"sequoia-\xfe"] {
            assert!(paths.contains(&tree.join(OsStr::from_bytes(native))));
        }

        if token == 1 {
            expected = paths;
        } else {
            assert_eq!(paths, expected);
        }
    }

    // Verify persisted Usage::Path frecency boosts a visited file to rank first in Files.
    let boosted = tree.join("group-60/nested").join(QUERY);
    stilra_desktop_search::search::remember(stilra_desktop_search::search::Usage::Path(&boosted));
    let mut boosted_req = request(5, QUERY);
    boosted_req.refresh = true;
    lanes.search(boosted_req).unwrap();
    let mut boosted_first = None;
    let start = Instant::now();
    while boosted_first.is_none() {
        let remaining = LIMIT.saturating_sub(start.elapsed());
        assert!(!remaining.is_zero() && wait_readable(replies.as_fd(), remaining).unwrap());
        replies
            .drain(|reply| {
                if let Reply::Search(Some(update)) = reply
                    && update.token == 5
                    && !update.scanning
                {
                    boosted_first = update.rows.first().map(|row| row.path.clone());
                }
            })
            .unwrap();
    }

    assert_eq!(boosted_first.as_deref(), Some(boosted.as_path()));
    lanes.cancel_search();
}
