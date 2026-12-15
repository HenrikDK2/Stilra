use super::*;

#[test]
fn old_metadata_cannot_complete_a_new_batch_after_visit_or_reload() {
    for (path, direction) in [
        ("elsewhere", Direction::Visit),
        ("shown", Direction::Reload),
    ] {
        let mut navigation = Navigation::new("shown".into());
        let entries = entries(1);
        let old = navigation.generation;
        navigation.metadata = Some(0);
        assert!(navigation.submit_metadata(&entries, |_, _| true).is_some());
        navigation.begin(old + 1, visit(path, direction));
        assert!(!navigation.finish_metadata(old));
        let next = navigation.pending.take().unwrap();
        navigation.show(next);
        navigation.changed.insert("file-0".into());
        assert_eq!(
            navigation.submit_metadata(&entries, |_, _| true),
            Some(true)
        );
        assert!(!navigation.finish_metadata(old));
        assert!(navigation.inflight_metadata);
        assert!(
            navigation
                .inflight_changes
                .contains(std::ffi::OsStr::new("file-0"))
        );
        assert!(navigation.finish_metadata(old + 1));
        assert!(!navigation.finish_metadata(old + 1));
    }
}
