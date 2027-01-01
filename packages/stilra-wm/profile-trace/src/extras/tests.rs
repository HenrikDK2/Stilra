#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use stilra_os_files::file_tree::Stage;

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
