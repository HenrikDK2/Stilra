use super::*;

#[test]
fn a_non_executable_app_image_without_a_suffix_opens_as_search_opens_it() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".files-open-")
            .unwrap();
    let app = stage.path().join("Editor");
    std::fs::write(&app, b"\x7fELF\x02\x01\x01\x00AI\x02\0\0\0\0\0").unwrap();

    assert!(matches!(
        resolve_file_action(&app, false),
        FileAction::Document(_)
    ));
}
