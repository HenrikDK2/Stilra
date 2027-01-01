//! A shared decode serves two differently shaped outputs. After the worker
//! releases the image, the transition path must recover the same crop.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn shared_jpeg_and_reloaded_transition_keep_the_same_crop() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/images");
    let mut pictures = Pictures::default();

    for name in [
        "1x1-baseline.jpg",
        "1x1-progressive.jpg",
        "2x1-baseline.jpg",
        "2x1-progressive.jpg",
        "2x2-baseline.jpg",
        "2x2-progressive.jpg",
        "gray.jpg",
    ] {
        let path = folder.join(name);
        let source = stilra_image::decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((source.width, source.height), (33, 17), "{name}");

        let mut stash = Stash::default();

        for (id, size, shared) in [(1, (37, 19), true), (2, (13, 31), false)] {
            let settings = Settings {
                path: Some(path.clone()),
                mode: Mode::Fill,
                ..Settings::defaults()
            };
            let expected =
                stilra_image::render(Some(&source), size.0, size.1, settings.mode, settings.color)
                    .unwrap();
            let ready = prepare_image(
                &mut pictures,
                &mut stash,
                Job {
                    compositor: None,
                    id,
                    generation: 1,
                    size,
                    settings,
                    playlist: None,
                    resume: None,
                    reload: false,
                    preview_later: true,
                    shared,
                },
            );

            assert_eq!(ready.playlist.last.as_ref(), Some(&path), "{name}");
            let pixels = ready.pixels.unwrap();
            assert_eq!(pixels, expected, "{name} on output {id}");

            if !shared {
                pictures.forget();
                assert_eq!(
                    ready.playlist.reload_last(size.0, size.1).unwrap(),
                    pixels,
                    "{name}"
                );
            }
        }
    }
}
