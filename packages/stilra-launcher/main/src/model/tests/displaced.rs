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
