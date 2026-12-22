use super::*;
use stilra_os::file_tree::Stage;

#[test]
fn wrapped_heap_reaches_the_component_summary() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".profile-wrapped-").unwrap();
    let data = r#"{"component":"panel","pid":130489,"heap_sites":{"sites":[]}}"#;
    fs::write(
        dir.path().join(".stilra-panel-wrapped-130489.heap.json"),
        data,
    )
    .unwrap();
    let requests = &mut crate::addr2line::Requests::default();
    let components = crate::memory_components::load(dir.path(), requests);
    let report = crate::memory_components::summarize(components, &Default::default());
    assert_eq!(report.items().len(), 1);
    assert_eq!(report.items()[0]["component"].s(), "panel");
}

#[test]
fn hidden_sidecars_require_a_known_binary_and_canonical_pid() {
    for name in [
        ".stilra-notify-wrapped-130487.wakeups.json",
        ".stilra-files-wrapped-136144.wakeups.json",
        ".panel-wrapped-1.wakeups.json",
        "wallpaper.wakeups.json",
    ] {
        assert!(selected(name, ".wakeups.json"), "{name}");
    }
    assert!(selected(".panel-wrapped-12.trace.json", ".trace.json"));
    assert!(!selected(
        ".panel-wrapped-12.evidence.json",
        ".evidence.json"
    ));
    for name in [
        ".heap.json",
        ".private.heap.json",
        ".private-wrapped-1.heap.json",
        ".stilra-panel-1.heap.json",
        "..panel-wrapped-1.heap.json",
        ".panel-wrapped-1.heap.json.part",
        ".panel-wrapped-1.partial.heap.json",
        ".panel-wrapped-0.heap.json",
        ".panel-wrapped-01.heap.json",
        ".panel-wrapped-+1.heap.json",
        ".panel-wrapped-4294967296.heap.json",
    ] {
        assert!(!selected(name, ".heap.json"), "{name}");
    }
}

#[test]
fn wrapped_symlinks_are_excluded() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".profile-links-").unwrap();
    let file = dir.path().join("private");
    fs::write(&file, "{}").unwrap();
    std::os::unix::fs::symlink(&file, dir.path().join(".panel-wrapped-5.trace.json")).unwrap();
    assert!(glob(dir.path(), ".trace.json").is_empty());
}
