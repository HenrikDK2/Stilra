//! A stamp is bound to the requested program and the selected linker.

use super::{Case, Json, fs, inputs, py};

#[test]
fn exchanged_tool_stamp_cannot_authorize_another_binary() {
    let case = Case::new("exchange");
    let matches = |saved| inputs::valid_header(saved, &case.root, "bench", &case.environment);
    assert!(!matches(&case.saved));
    let mut renamed = case.saved.clone();
    renamed.set("tool", Json::str("bench"));
    assert!(!matches(&renamed));
    assert!(!inputs::valid_header(
        &renamed,
        &case.root,
        "dev",
        &case.environment
    ));
}

#[test]
fn editing_the_linker_changes_selection() {
    let case = Case::new("linker");
    let script = py::path(&case.root).join("tools/scripts/dev/mold-linker");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "old").unwrap();
    let before = inputs::selection(&case.root, &case.environment).unwrap();
    fs::write(&script, "changed").unwrap();
    assert!(inputs::selection(&case.root, &case.environment).unwrap() != before);
}
