use super::*;

#[test]
fn invalid_snapshot_cannot_replace_working_preferences() {
    for source in [
        "files {\n hidden = yes\n single-click = maybe\n}\n",
        "files {\n hidden = yes\n",
        "files {\n broken\n}\n",
        "files {\n sort = wrong\n}\n",
        "files {\n hidden = yes\n}\n}\n",
    ] {
        assert!(!Settings::candidate(source).1, "{source}");
    }
}

#[test]
fn failed_read_is_not_an_empty_snapshot() {
    assert!(Settings::reload(Path::new("/dev/null")).is_none());
    assert!(Settings::candidate("").1);
}

#[test]
fn valid_reload_succeeds_and_startup_keeps_tolerant_defaults() {
    let source = "files {\n hidden = yes\n single-click = no\n}\n";
    let (settings, valid) = Settings::candidate(source);
    assert!(valid && settings.hidden && !settings.single_click);
    assert!(Settings::parse("files {\n hidden = yes\n invalid\n}\n").hidden);
}
