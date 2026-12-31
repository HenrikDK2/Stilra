#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

mod generation;
use super::super::{Direction, Visit};
use super::*;
use files_core::Kind;

fn entries(count: usize) -> Entries {
    let mut entries = Entries::default();
    for index in 0..count {
        entries
            .push(format!("file-{index}").as_ref(), Kind::File)
            .unwrap();
    }
    entries
}

fn visit(path: &str, direction: Direction) -> Visit {
    Visit {
        path: path.into(),
        direction,
        start: 0,
        sized: false,
        rescan_before_visit: false,
    }
}

#[test]
fn rejected_changes_remain_pending_for_the_next_submission() {
    let mut navigation = Navigation::new("shown".into());
    navigation
        .changed
        .extend(["created", "removed"].map(OsString::from));
    navigation.metadata = Some(17);
    let expected: Vec<_> = navigation.changed.iter().cloned().collect();
    let entries = Entries::default();

    assert_eq!(
        navigation.submit_metadata(&entries, |names, dirty| {
            assert!(dirty);
            assert_eq!(names, expected);
            false
        }),
        None
    );
    assert_eq!(
        navigation.changed.iter().cloned().collect::<Vec<_>>(),
        expected
    );
    assert_eq!(navigation.metadata, Some(17));
    assert!(!navigation.inflight_metadata);

    assert_eq!(
        navigation.submit_metadata(&entries, |names, dirty| {
            assert!(dirty);
            assert_eq!(names, expected);
            true
        }),
        Some(true)
    );
    assert!(navigation.changed.is_empty());
    assert_eq!(
        navigation
            .inflight_changes
            .iter()
            .cloned()
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(navigation.metadata, Some(17));
}

#[test]
fn rejected_initial_batch_does_not_skip_entries() {
    let entries = entries(BATCH + 2);
    let mut navigation = Navigation::new("shown".into());
    navigation.metadata = Some(0);
    let mut rejected = Vec::new();

    assert_eq!(
        navigation.submit_metadata(&entries, |names, dirty| {
            assert!(!dirty);
            assert_eq!(names.len(), BATCH);
            rejected = names;
            false
        }),
        None
    );
    assert_eq!(navigation.metadata, Some(0));
    assert!(!navigation.inflight_metadata);

    assert_eq!(
        navigation.submit_metadata(&entries, |names, dirty| {
            assert!(!dirty);
            assert_eq!(names, rejected);
            true
        }),
        Some(false)
    );
    assert_eq!(navigation.metadata, Some(BATCH));
    assert!(navigation.inflight_metadata);
}

#[test]
fn failed_navigation_restores_inflight_changes_and_later_events() {
    let mut navigation = Navigation::new("shown".into());
    navigation
        .changed
        .extend(["created", "removed"].map(OsString::from));
    navigation.metadata = Some(17);
    let entries = Entries::default();
    assert_eq!(
        navigation.submit_metadata(&entries, |_, _| true),
        Some(true)
    );
    navigation
        .changed
        .extend(["created", "later"].map(OsString::from));

    navigation.begin(2, visit("unavailable", Direction::Visit));
    let pending = navigation.pending.take().unwrap();
    navigation.failed(&pending);

    assert_eq!(navigation.history.path(), std::path::Path::new("shown"));
    assert!(!navigation.inflight_metadata);
    assert_eq!(navigation.metadata, Some(17));
    assert_eq!(
        navigation.submit_metadata(&entries, |names, dirty| {
            assert!(dirty);
            assert_eq!(names, ["created", "later", "removed"].map(OsString::from));
            true
        }),
        Some(true)
    );
}

#[test]
fn failed_navigation_restarts_the_interrupted_initial_batch() {
    let entries = entries(BATCH + 2);
    let mut navigation = Navigation::new("shown".into());
    navigation.metadata = Some(0);
    let mut interrupted = Vec::new();
    assert_eq!(
        navigation.submit_metadata(&entries, |names, _| {
            interrupted = names;
            true
        }),
        Some(false)
    );
    assert_eq!(navigation.metadata, Some(BATCH));

    navigation.begin(2, visit("unavailable", Direction::Visit));
    let pending = navigation.pending.take().unwrap();
    navigation.failed(&pending);

    assert_eq!(navigation.metadata, Some(0));
    assert_eq!(
        navigation.submit_metadata(&entries, |names, dirty| {
            assert!(!dirty);
            assert_eq!(names, interrupted);
            true
        }),
        Some(false)
    );
}

#[test]
fn finished_metadata_keeps_changes_that_arrived_during_the_batch() {
    let mut navigation = Navigation::new("shown".into());
    navigation.changed.insert("changed".into());
    let entries = Entries::default();
    assert_eq!(
        navigation.submit_metadata(&entries, |_, _| true),
        Some(true)
    );
    navigation
        .changed
        .extend(["changed", "later"].map(OsString::from));

    assert!(navigation.finish_metadata(navigation.generation));

    assert!(!navigation.inflight_metadata);
    assert!(navigation.inflight_changes.is_empty());
    assert_eq!(
        navigation.submit_metadata(&entries, |names, dirty| {
            assert!(dirty);
            assert_eq!(names, ["changed", "later"].map(OsString::from));
            true
        }),
        Some(true)
    );
}

#[test]
fn failed_visit_restores_a_rescan_without_repeating_a_failed_reload() {
    let mut navigation = Navigation::new("shown".into());
    navigation.rescan = true;
    navigation.begin(2, visit("unavailable", Direction::Visit));
    assert!(!navigation.rescan);
    let pending = navigation.pending.take().unwrap();
    navigation.failed(&pending);
    assert!(navigation.rescan);

    navigation.begin(3, visit("shown", Direction::Reload));
    let pending = navigation.pending.take().unwrap();
    navigation.failed(&pending);
    assert!(!navigation.rescan);
}

#[test]
fn successful_visit_retires_old_refresh_work_and_commits_history() {
    let mut navigation = Navigation::new("shown".into());
    navigation.changed.insert("old-file".into());
    navigation.rescan = true;
    navigation.begin(2, visit("next", Direction::Visit));
    assert_eq!(navigation.history.path(), std::path::Path::new("shown"));

    let pending = navigation.pending.take().unwrap();
    navigation.show(pending);

    assert_eq!(navigation.history.path(), std::path::Path::new("next"));
    assert_eq!(
        navigation.history.back(),
        Some(std::path::Path::new("shown"))
    );
    assert!(navigation.changed.is_empty());
    assert!(navigation.pending.is_none());
}

#[test]
fn interrupted_change_batches_keep_the_bound_and_request_a_rescan() {
    let mut navigation = Navigation::new("shown".into());
    navigation
        .changed
        .extend((0..BATCH).map(|index| OsString::from(format!("old-{index}"))));
    assert_eq!(
        navigation.submit_metadata(&Entries::default(), |_, _| true),
        Some(true)
    );
    navigation
        .changed
        .extend((0..BATCH).map(|index| OsString::from(format!("new-{index}"))));

    navigation.begin(2, visit("unavailable", Direction::Visit));
    let pending = navigation.pending.take().unwrap();
    navigation.failed(&pending);

    assert_eq!(navigation.changed.len(), BATCH);
    assert!(navigation.inflight_changes.is_empty());
    assert!(navigation.rescan);
}

#[test]
fn replacement_visit_keeps_refresh_work_from_visits_and_reloads() {
    for direction in [Direction::Visit, Direction::Reload] {
        let mut navigation = Navigation::new("shown".into());
        navigation.rescan = true;
        navigation.begin(2, visit("first", direction));
        navigation.begin(3, visit("second", Direction::Visit));
        assert!(!navigation.rescan);

        let pending = navigation.pending.take().unwrap();
        navigation.failed(&pending);

        assert!(navigation.rescan);
        assert_eq!(navigation.history.path(), std::path::Path::new("shown"));
    }
}

#[test]
fn only_identical_intermediate_size_refreshes_can_skip_redraw() {
    let mut listing = entries(2);
    let id = listing.all().next().unwrap();
    listing.set_metadata(id, 12, Some(40));
    let folder = listing.push("folder".as_ref(), Kind::Directory).unwrap();
    listing.set_metadata(folder, 4096, Some(5));
    listing.set_directory_size(folder, Some(500));
    listing.view(Default::default(), true, "");
    let row = |name: &str, kind, size, modified| {
        (
            OsString::from(name),
            Some(Metadata {
                size,
                modified,
                kind,
            }),
        )
    };
    let file = row("file-0", Kind::File, 12, Some(40));
    let mut rows = vec![file, row("folder", Kind::Directory, 4096, Some(5))];
    let mut nav = Navigation::new("shown".into());
    nav.metadata = Some(2);
    assert!(!nav.unchanged_refresh(&listing, &rows, false));
    nav.size_settled = true;
    assert!(nav.unchanged_refresh(&listing, &rows, false));
    assert!(!nav.unchanged_refresh(&listing, &rows, true));
    nav.metadata = None;
    assert!(!nav.unchanged_refresh(&listing, &rows, false));

    nav.metadata = Some(2);
    for different in [
        ("folder".into(), None),
        row("new", Kind::File, 12, Some(40)),
        row("file-1", Kind::File, 12, Some(40)),
        row("file-0", Kind::Link, 12, Some(40)),
        row("file-0", Kind::File, 11, Some(40)),
        row("file-0", Kind::File, 12, None),
        row("folder", Kind::Directory, 4096, Some(6)),
    ] {
        rows[1] = different;
        assert!(!nav.unchanged_refresh(&listing, &rows, false));
    }
}
