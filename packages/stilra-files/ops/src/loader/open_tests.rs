#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn a_non_executable_app_image_says_why_it_does_not_start() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".files-open-")
            .unwrap();

    for name in ["Editor", "Editor.AppImage"] {
        let app = stage.path().join(name);
        std::fs::write(&app, b"\x7fELF\x02\x01\x01\x00AI\x02\0\0\0\0\0").unwrap();

        let FileAction::Refused(reason) = resolve_file_action(&app, false) else {
            panic!("{name} must say why it does not start");
        };

        assert!(reason.contains("Drag it to the dock"), "{reason}");
    }
}
