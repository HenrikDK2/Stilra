use super::*;
use std::{io::ErrorKind, os::unix::fs::symlink};

fn nul_bytes(name: &str) -> Value {
    let mut raw: Vec<Value> = name.bytes().map(Value::Byte).collect();
    raw.push(Value::Byte(0));
    Value::Array(Value::Byte(0).ty(), raw)
}

fn save_files_body(names: impl IntoIterator<Item = &'static str>) -> Vec<Value> {
    let files: Vec<Value> = names.into_iter().map(nul_bytes).collect();
    let file_ty = Value::Array(Value::Byte(0).ty(), vec![]).ty();
    vec![
        Value::Path("/org/freedesktop/portal/desktop/request/1/t".into()),
        Value::String(String::new()),
        Value::String(String::new()),
        Value::String("Save".into()),
        Value::dict_sv([("files".to_owned(), Value::Array(file_ty, files))]),
    ]
}

#[test]
fn save_files_distinguishes_taken_missing_and_unusable_destinations() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".chooser-").unwrap();
    let folder = stage.path();
    symlink("missing", folder.join("notes.txt")).unwrap();
    let selection = Selection {
        filters: vec![],
        names: vec!["notes.txt".into(), "notes.txt".into()],
    };

    assert_eq!(
        selection
            .resolve(
                Mode::Directory(DirectoryAction::SaveHere),
                vec![folder.into()],
                || false
            )
            .unwrap(),
        [folder.join("notes (1).txt"), folder.join("notes (2).txt")]
    );
    let file = folder.join("regular");
    std::fs::write(&file, []).unwrap();
    assert_eq!(
        selection
            .resolve(
                Mode::Directory(DirectoryAction::SaveHere),
                vec![file],
                || false
            )
            .unwrap_err()
            .kind(),
        ErrorKind::NotADirectory
    );
}

#[test]
fn save_files_rejects_empty_and_over_cap_and_dedups_at_cap_linearly() {
    assert!(decode("SaveFiles", &save_files_body([])).is_none());
    assert!(
        decode(
            "SaveFiles",
            &save_files_body(vec!["a.txt"; MAX_SAVE_FILES + 1])
        )
        .is_none()
    );

    let (_, _, selection) = decode(
        "SaveFiles",
        &save_files_body(vec!["dup.txt"; MAX_SAVE_FILES]),
    )
    .unwrap();
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".chooser-").unwrap();
    let folder = stage.path();
    let resolved = selection
        .resolve(
            Mode::Directory(DirectoryAction::SaveHere),
            vec![folder.into()],
            || false,
        )
        .unwrap();
    assert_eq!(resolved.len(), MAX_SAVE_FILES);
    assert_eq!(resolved[0], folder.join("dup.txt"));
    assert_eq!(
        resolved[MAX_SAVE_FILES - 1],
        folder.join(format!("dup ({}).txt", MAX_SAVE_FILES - 1))
    );
    let unique: HashSet<_> = resolved.iter().collect();
    assert_eq!(unique.len(), MAX_SAVE_FILES);
}

fn filter_rule(pattern: &str) -> Value {
    Value::Struct(vec![Value::U32(0), Value::String(pattern.into())])
}

fn filter_value(label: &str, rule_count: usize) -> Value {
    let rules: Vec<Value> = (0..rule_count).map(|_| filter_rule("*.txt")).collect();
    let rule_ty = filter_rule("*.txt").ty();
    Value::Struct(vec![
        Value::String(label.into()),
        Value::Array(rule_ty, rules),
    ])
}

fn open_file_body(filters: Vec<Value>) -> Vec<Value> {
    let filter_ty = filter_value("Text", 0).ty();
    vec![
        Value::Path("/org/freedesktop/portal/desktop/request/1/open".into()),
        Value::String(String::new()),
        Value::String(String::new()),
        Value::String("Open".into()),
        Value::dict_sv([("filters".to_owned(), Value::Array(filter_ty, filters))]),
    ]
}

#[test]
fn open_file_rejects_over_filter_and_rule_caps() {
    let at_filter_cap = (0..MAX_FILTERS).map(|_| filter_value("Text", 1)).collect();
    assert!(decode("OpenFile", &open_file_body(at_filter_cap)).is_some());

    let over_filter_cap = (0..=MAX_FILTERS).map(|_| filter_value("Text", 1)).collect();
    assert!(decode("OpenFile", &open_file_body(over_filter_cap)).is_none());

    let at_rule_cap = vec![filter_value("Text", MAX_FILTER_RULES)];
    assert!(decode("OpenFile", &open_file_body(at_rule_cap)).is_some());

    let over_rule_cap = vec![filter_value("Text", MAX_FILTER_RULES + 1)];
    assert!(decode("OpenFile", &open_file_body(over_rule_cap)).is_none());
}

#[test]
fn cancelling_a_collision_search_checks_each_suffix() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".chooser-busy-")
            .unwrap();
    for name in ["a.txt", "a (1).txt", "a (2).txt", "a (3).txt"] {
        std::fs::write(stage.path().join(name), []).unwrap();
    }
    let (_, _, selection) = decode("SaveFiles", &save_files_body(["a.txt"])).unwrap();
    let checked = std::cell::Cell::new(0);
    let error = selection
        .resolve(
            Mode::Directory(DirectoryAction::SaveHere),
            vec![stage.path().into()],
            || {
                checked.set(checked.get() + 1);
                checked.get() == 4
            },
        )
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Interrupted);
}
