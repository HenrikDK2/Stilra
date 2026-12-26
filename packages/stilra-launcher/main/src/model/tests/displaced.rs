use super::*;

#[test]
fn displaced_selection_waits_for_final_results_and_does_not_open_a_substitute() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    seek.motion.animate_scroll = false;
    seek.receive_matches(paths(&["a", "b", "c", "d"]), monotonic_ns());
    seek.select(3, monotonic_ns());
    let mut partial = paths(&["x"]);
    partial.scanning = true;
    seek.receive_matches(partial, monotonic_ns());
    assert_eq!(seek.selected, 3);
    assert_eq!(seek.results.rows.len(), 4);
    seek.intent = Intent::WaitingToOpen {
        containing_folder: false,
    };
    seek.receive_matches(paths(&["x"]), monotonic_ns());
    assert_eq!(seek.results.rows.len(), 1);
    assert_eq!((seek.selected, seek.scroll), (0, 0));
    assert!(!seek.searching && !seek.selected_by_user);
    assert!(matches!(seek.intent, Intent::Editing));
    assert!(seek.action.is_none());
}

#[test]
fn displaced_selection_clears_on_empty_final_results() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    seek.receive_matches(paths(&["a", "b"]), monotonic_ns());
    seek.select(1, monotonic_ns());
    seek.receive_matches(paths(&[]), monotonic_ns());
    assert!(seek.results.rows.is_empty());
    assert_eq!((seek.selected, seek.scroll), (0, 0));
    seek.accept(false);
    assert!(seek.action.is_none());
}

#[test]
fn replacing_query_cancels_the_unstarted_scroll() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    seek.scrolling.step(&mut seek.scroll, 500, true, 0, 200.);
    assert!(seek.scrolling.animating());
    seek.query.replace("replacement");
    seek.sync_query(1);
    assert!(!seek.scrolling.animating());
    assert_eq!(seek.scroll, 0);
}

#[test]
fn missing_interim_row_cannot_activate_from_retained_rows() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    seek.receive_matches(paths(&["a", "b"]), 0);
    seek.select(1, 1);
    let mut interim = paths(&["x"]);
    interim.scanning = true;
    seek.receive_matches(interim, 2);

    seek.accept(false);
    assert!(seek.update(KeyMods::NONE).is_continue());
    assert!(seek.action.is_none());
    assert!(matches!(seek.intent, Intent::WaitingToOpen { .. }));
    seek.receive_matches(paths(&["b", "x"]), 3);
    assert!(seek.update(KeyMods::NONE).is_break());
    assert_eq!(seek.selected, 0);
    assert!(seek.action.is_some());
}
