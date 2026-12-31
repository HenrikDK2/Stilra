use files_ops::{
    launcher::{decode_icon, icon},
    loader::{ALL_SIDES, FileArt, LIST_SIDES, TILE_SIDES},
    thumb::{self, Limits},
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use stilra_icons_themes::{Desktop, FileArtCache, IconLookup};
use stilra_os_files::file_tree::Stage;

#[test]
fn launcher_theme_fallback_preserves_limits_and_cache_identity() {
    // XDG directories are process-wide. Give the worker its own icon tree.
    if env::var_os("ISOLATED_FILES_THEME").is_none() {
        let stage = Stage::with_prefix(&env::temp_dir(), ".files-theme-").unwrap();
        let root = stage.path();
        let output = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("ISOLATED_FILES_THEME", "1")
            .env("HOME", root)
            .env("XDG_DATA_HOME", root)
            .env("XDG_DATA_DIRS", root.join("unused"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .arg("--exact")
            .arg("launcher_theme_fallback_preserves_limits_and_cache_identity")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(root.join("no-fallback-id.desktop").is_file());
        return;
    }

    let root = PathBuf::from(env::var_os("XDG_DATA_HOME").unwrap());
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".files-theme-")
    );
    check_artwork(&root);
}

fn check_artwork(root: &Path) {
    let theme = root.join("icons").join(stilra_icons_themes::DEFAULT_THEME);
    let first = theme.join("32/apps");
    let later = theme.join("64/apps");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&later).unwrap();
    fs::write(
        theme.join("index.theme"),
        "[Icon Theme]\nDirectories=32/apps,64/apps\n[32/apps]\nSize=32\n[64/apps]\nSize=64\n",
    )
    .unwrap();

    let path = root.join("no-fallback-id.desktop");
    fs::write(
        &path,
        "[Desktop Entry]\nType=Application\nName=Sample\nExec=sample\nIcon=files-test-sample\n",
    )
    .unwrap();
    let svg = first.join("files-test-sample.svg");
    fs::write(first.join("files-test-sample.png"), b"broken png").unwrap();
    fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="red"/></svg>"#).unwrap();

    let mut lookup = Some(IconLookup::new(Desktop::NONE));
    let regular = lookup
        .as_mut()
        .unwrap()
        .named("files-test-sample", 32, 1)
        .unwrap();

    let limits = Limits::default();
    let mut preview = |limits| icon(&mut lookup, &path, (32, 32), limits);
    let tile = preview(limits).unwrap();
    assert_eq!(&*tile.pixels, regular.pixels);
    assert_eq!(
        tile.pixels,
        decode_icon(&svg, (32, 32), limits).unwrap().pixels
    );

    assert!(decode_icon(&svg, (32, 32), Limits { bytes: 8, ..limits }).is_none());
    assert!(
        preview(Limits {
            bytes: 90,
            ..limits
        })
        .is_none()
    );
    assert!(
        preview(Limits {
            pixels: 1023,
            ..limits
        })
        .is_none()
    );

    check_zoom_cache();
    check_changed_icon(path, &svg, &later.join("files-test-sample.svg"));
}

fn check_changed_icon(path: PathBuf, svg: &Path, alternative: &Path) {
    let mut loader = thumb::Loader::default();
    let mut load = || {
        let result = loader.load(thumb::Request {
            slot: 0,
            path: path.clone(),
            size: (32, 32),
            limits: Limits {
                scope: thumb::Scope::All,
                ..Limits::default()
            },
            policy_revision: 0,
            generation: 0,
            active_generation: Default::default(),
        });
        let thumb::Result::Finished(tile) = result else {
            panic!("expected launcher preview")
        };

        tile.map(|ready| {
            assert!(!ready.hit);
            ready.tile.pixels[0]
        })
    };

    assert_eq!(load(), Some(0xffff0000));
    fs::write(svg, "unsupported").unwrap();
    fs::write(
        alternative,
        r#"<svg width="32" height="32"><rect width="32" height="32" fill="blue"/></svg>"#,
    )
    .unwrap();
    assert_eq!(load(), Some(0xff0000ff));
    fs::remove_file(alternative).unwrap();
    assert_eq!(load(), None);
    fs::remove_file(svg).unwrap();
    fs::remove_file(svg.with_extension("png")).unwrap();
    assert_eq!(load(), None);
}

fn check_zoom_cache() {
    let mut cache = FileArtCache::default();
    let name = "files-test-sample";
    for sides in [LIST_SIDES, TILE_SIDES, ALL_SIDES] {
        let (_, art) = FileArt::load(&[vec![name.into()]], sides).pop().unwrap();
        cache.insert(art);
    }

    assert_eq!(cache.len(), 4);
    for (wanted, expected) in [
        (20, 48),
        (24, 48),
        (28, 48),
        (36, 48),
        (48, 48),
        (64, 64),
        (74, 74),
        (96, 92),
        (128, 92),
    ] {
        let (side, pixels) = cache.image(name, wanted).unwrap();
        assert_eq!(side, expected);
        assert_eq!(pixels.len(), side * side);
    }

    assert!(cache.image("other", 48).is_none());
}
