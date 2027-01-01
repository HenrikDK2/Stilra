//! An AppImage without its name suffix or execute bit is still shown as one.

use std::{env, fs, path::Path};

use files_ops::thumb::{self, Limits, Program};
use stilra_os_files::file_tree::Stage;

fn load(path: &Path) -> thumb::Result {
    thumb::Loader::default().load(thumb::Request {
        slot: 0,
        path: path.to_owned(),
        size: (32, 32),
        limits: Limits {
            scope: thumb::Scope::All,
            ..Limits::default()
        },
        policy_revision: 0,
        generation: 0,
        active_generation: Default::default(),
    })
}

#[test]
fn an_app_image_is_identified_by_its_content() {
    let stage = Stage::with_prefix(&env::temp_dir(), ".files-app-image-").unwrap();
    let app = stage.path().join("Editor");
    // A real ELF header with the type 2 AppImage mark.
    let mut bytes = fs::read(env::current_exe().unwrap()).unwrap();
    bytes.truncate(4096);
    bytes[8..11].copy_from_slice(b"AI\x02");
    fs::write(&app, bytes).unwrap();
    let notes = stage.path().join("notes");
    fs::write(&notes, "plain text").unwrap();

    assert!(matches!(
        load(&app),
        thumb::Result::Program(Program::AppImage)
    ));
    assert!(matches!(load(&notes), thumb::Result::Finished(None)));
}
