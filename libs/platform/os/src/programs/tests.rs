use super::is_known;

#[test]
fn only_whole_names_are_known() {
    assert!(is_known("panel") && is_known("stilra-panel"));
    assert!(!is_known("") && !is_known("private") && !is_known("stilra-panel-1"));
}
