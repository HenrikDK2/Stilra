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
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".chooser-").unwrap();
    let folder = stage.path();
    symlink("missing", folder.join("notes.txt")).unwrap();
    let selection = Selection {
        filters: vec![],
        names: vec!["notes.txt".into(), "notes.txt".into()],
    };

    assert_eq!(
        selection.paths(vec![folder.into()]).unwrap(),
        [folder.join("notes (1).txt"), folder.join("notes (2).txt")]
    );
    let file = folder.join("regular");
    std::fs::write(&file, []).unwrap();
    assert_eq!(
        selection.paths(vec![file]).unwrap_err().kind(),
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
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".chooser-").unwrap();
    let folder = stage.path();
    let resolved = selection.paths(vec![folder.into()]).unwrap();
    assert_eq!(resolved.len(), MAX_SAVE_FILES);
    assert_eq!(resolved[0], folder.join("dup.txt"));
    assert_eq!(
        resolved[MAX_SAVE_FILES - 1],
        folder.join(format!("dup ({}).txt", MAX_SAVE_FILES - 1))
    );
    let unique: HashSet<_> = resolved.iter().collect();
    assert_eq!(unique.len(), MAX_SAVE_FILES);
}
