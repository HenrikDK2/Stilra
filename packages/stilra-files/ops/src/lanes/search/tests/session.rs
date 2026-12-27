use std::{fs, os::unix::fs::symlink};

use stilra_desktop_search::path_search::Activity;
use stilra_os_files::file_tree::Stage;

use super::{super::desktop, request, run_fresh};

#[test]
fn warm_cache_reuses_tree_on_refinement_and_invalidates_on_refresh_hidden_or_root_change() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-cache-").unwrap();
    let root = fixture.path().join("root");
    let other = fixture.path().join("other");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(root.join("firefox.txt"), b"").unwrap();
    fs::write(root.join("folder.txt"), b"").unwrap();
    fs::write(root.join(".fire-hidden.txt"), b"").unwrap();
    fs::write(other.join("fire-other.txt"), b"").unwrap();

    let mut cache = None;
    let first = request(1, &root, "f", false)
        .run_with(
            &mut cache,
            &|_| Activity::default(),
            &|_| false,
            || false,
            |_| {},
        )
        .unwrap();
    assert_eq!(first.rows.len(), 2);
    assert!(cache.as_ref().unwrap().is_complete());

    // Create a new file on disk after cache completes: warm refinement must NOT re-walk disk.
    fs::write(root.join("fire-new.txt"), b"").unwrap();
    let refined = request(2, &root, "fire", false)
        .run_with(
            &mut cache,
            &|_| Activity::default(),
            &|_| false,
            || false,
            |_| {},
        )
        .unwrap();
    assert_eq!(refined.rows.len(), 1);
    assert_eq!(refined.rows[0].path, root.join("firefox.txt"));

    // Explicit refresh invalidates the cache and picks up the new file.
    let mut refreshed_req = request(3, &root, "fire", false);
    refreshed_req.refresh = true;
    let refreshed = refreshed_req
        .run_with(
            &mut cache,
            &|_| Activity::default(),
            &|_| false,
            || false,
            |_| {},
        )
        .unwrap();
    assert_eq!(refreshed.rows.len(), 2);

    // Toggling hidden invalidates the cache and includes dotfiles.
    let with_hidden = request(4, &root, "fire", true)
        .run_with(
            &mut cache,
            &|_| Activity::default(),
            &|_| false,
            || false,
            |_| {},
        )
        .unwrap();
    assert_eq!(with_hidden.rows.len(), 3);

    // Switching root invalidates the cache.
    let switched = request(5, &other, "fire", false)
        .run_with(
            &mut cache,
            &|_| Activity::default(),
            &|_| false,
            || false,
            |_| {},
        )
        .unwrap();
    assert_eq!(switched.rows.len(), 1);
    assert_eq!(switched.rows[0].path, other.join("fire-other.txt"));
}

#[test]
fn desktop_metadata_matches_safely_without_following_symlinks_or_oversized_files() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-desktop-").unwrap();
    let root = fixture.path().join("apps");
    let outside = fixture.path().join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let browser = root.join("org.example.app.desktop");
    fs::write(
        &browser,
        "[Desktop Entry]\nType=Application\nName=Firefox\nGenericName=Web Browser\nKeywords=Internet;Café;\nExec=firefox\n",
    )
    .unwrap();

    // Symlink .desktop file must NOT follow the target to read metadata.
    let secret = outside.join("secret.desktop");
    fs::write(
        &secret,
        "[Desktop Entry]\nType=Application\nName=SecretTarget\nExec=true\n",
    )
    .unwrap();
    symlink(&secret, root.join("linked.desktop")).unwrap();

    // Oversized .desktop file (> 128 KiB) must be skipped safely.
    let mut big = String::from("[Desktop Entry]\nType=Application\nName=HugeApp\nComment=");
    big.push_str(&"a".repeat(desktop::MAX_DESKTOP_BYTES as usize + 1024));
    fs::write(root.join("oversized.desktop"), big).unwrap();

    // Hidden=true .desktop metadata must be ignored.
    fs::write(
        root.join("deleted.desktop"),
        "[Desktop Entry]\nType=Application\nName=GhostApp\nHidden=true\nExec=true\n",
    )
    .unwrap();

    for query in ["firefox", "browser", "internet", "cafe"] {
        let result = run_fresh(request(1, &root, query, false), || false, |_| {}).unwrap();
        assert_eq!(result.rows.len(), 1, "{query}");
        assert_eq!(result.rows[0].path, browser, "{query}");
    }

    for blocked in ["secrettarget", "hugeapp", "ghostapp"] {
        let result = run_fresh(request(2, &root, blocked, false), || false, |_| {}).unwrap();
        assert!(result.rows.is_empty(), "{blocked} should not match");
    }
}

#[test]
fn activity_frecency_boosts_visited_paths_above_ties() {
    let fixture = Stage::with_prefix(&std::env::temp_dir(), ".files-frecency-").unwrap();
    let root = fixture.path();
    let a = root.join("a/report.pdf");
    let b = root.join("b/report.pdf");
    fs::create_dir_all(a.parent().unwrap()).unwrap();
    fs::create_dir_all(b.parent().unwrap()).unwrap();
    fs::write(&a, b"").unwrap();
    fs::write(&b, b"").unwrap();

    let mut cache = None;
    let boosted = request(1, root, "report", false)
        .run_with(
            &mut cache,
            &|path| {
                if path == b {
                    Activity {
                        count: 5,
                        recency: 10,
                    }
                } else {
                    Activity::default()
                }
            },
            &|dir| dir == b.parent().unwrap(),
            || false,
            |_| {},
        )
        .unwrap();
    assert_eq!(boosted.rows.len(), 2);
    assert_eq!(boosted.rows[0].path, b);
    assert_eq!(boosted.rows[1].path, a);
}
