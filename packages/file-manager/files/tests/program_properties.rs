#[test]
fn properties_previews_only_one_regular_program_within_icon_limits() {
    use files_ops::{
        properties::{Artwork, Properties},
        thumb::Limits,
    };
    use std::{env, fs, os::unix::fs::symlink, sync::atomic::AtomicBool};
    use stilra_journey::files_b::{pe, resource_tree, solid_png};
    use stilra_os::file_tree::Stage;

    let dir = Stage::with_prefix(&env::temp_dir(), ".files-properties-").unwrap();
    let file = dir.path().join("Launcher.15.2.ExE");
    let link = dir.path().join("Link.EXE");
    fs::write(&file, pe(&resource_tree(&solid_png(0xe415a1)), None)).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(153_900_000)
        .unwrap();
    symlink(&file, &link).unwrap();
    let preview = |paths: &[std::path::PathBuf], limits, stopped| {
        Properties::read(paths, limits, &AtomicBool::new(stopped))
            .unwrap()
            .preview
    };
    let limits = Limits::default();
    let single = std::slice::from_ref(&file);
    let Some(Artwork::Program(tile)) = preview(single, limits, false) else {
        panic!("missing program artwork");
    };
    assert_eq!(tile.size, (144, 144));
    assert_eq!(tile.pixels[72 * 144 + 72], 0xffe415a1);
    assert!(preview(single, Limits { bytes: 1, ..limits }, false).is_none());
    assert!(
        preview(
            single,
            Limits {
                pixels: 1,
                ..limits
            },
            false
        )
        .is_none()
    );
    assert!(preview(single, limits, true).is_none());
    assert!(preview(std::slice::from_ref(&link), limits, false).is_none());
    assert!(preview(&[file.clone(), link], limits, false).is_none());
    fs::write(&file, b"MZ").unwrap();
    assert!(preview(single, limits, false).is_none());
}
