use super::Resolver;
use crate::Desktop;

#[test]
fn named_icons_try_the_next_format_after_a_decode_failure() {
    use std::fs;
    use stilra_os::file_tree::Stage;

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-decode-").unwrap();
    let root = stage.path().join("theme");
    let apps = root.join("16/apps");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        root.join("index.theme"),
        "[Icon Theme]\nDirectories=16/apps,32/apps\n[16/apps]\nSize=16\n[32/apps]\nSize=32\n",
    )
    .unwrap();
    fs::write(apps.join("sample.png"), []).unwrap();
    fs::write(apps.join("sample.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"><rect width="1" height="1" fill="#ff0000"/></svg>"##,
    ).unwrap();
    fs::write(apps.join("empty.png"), []).unwrap();
    let later = root.join("32/apps");
    fs::create_dir_all(&later).unwrap();
    fs::write(apps.join("other.png"), b"broken").unwrap();
    fs::copy(apps.join("sample.svg"), later.join("other.svg")).unwrap();
    let mut lookup = super::IconLookup(Resolver {
        themes: crate::themes::Themes::with_chain(
            crate::theme::chain(&["theme"], &[stage.path().to_path_buf()]),
            Vec::new(),
        ),
        applications: (Desktop::NONE.applications)(),
    });

    let mut attempts = Vec::new();
    let mut preview = |limit| {
        lookup.theme_map("sample", 16, |path| {
            attempts.push(path.to_owned());
            let bytes = stilra_sys::fs::read_regular_limited(path, limit).ok()?;
            crate::decode_icon(&bytes, 16)
        })
    };
    assert!(preview(1).is_none());
    let tile = preview(4096).unwrap();
    assert_eq!(
        attempts,
        [
            apps.join("sample.png"),
            apps.join("sample.svg"),
            apps.join("sample.png"),
            apps.join("sample.svg")
        ]
    );
    let raster = lookup.named("sample", 16, 1).unwrap();
    assert_eq!(tile.pixels, raster.pixels);

    let mut paths = Vec::new();
    let other = lookup
        .theme_map("other", 16, |path| {
            paths.push(path.to_owned());
            let bytes = stilra_sys::fs::read_regular_limited(path, 4096).ok()?;
            crate::decode_icon(&bytes, 16)
        })
        .unwrap();
    assert_eq!(paths, [apps.join("other.png"), later.join("other.svg")]);
    assert_eq!(other.pixels, raster.pixels);
    assert_eq!(other.pixels, lookup.named("other", 16, 1).unwrap().pixels);
    assert_eq!(raster.side, 16);
    assert_eq!(raster.pixels[0], 0xffff0000);
    assert!(lookup.named("empty", 16, 1).is_none());
}

#[test]
fn client_names_never_become_paths() {
    let resolver = Resolver::build(&["hicolor"], (Desktop::NONE.applications)());

    for hostile in ["/etc/passwd", "../../etc/x", "a/b", "/home/u/x.svg"] {
        let load = resolver.start(hostile, Some(hostile), 24, 1);
        assert!(load.names.is_empty(), "{hostile}: {:?}", load.names);
    }

    let load = resolver.start("Firefox-Dev", Some("firefox"), 24, 1);
    assert!(load.names.iter().any(|name| name == "Firefox-Dev"));
    assert!(load.names.iter().any(|name| name == "firefox-dev"));
}

#[test]
fn rejects_special_and_oversized_artwork_and_resolves_linked_icon() {
    use std::{fs, os::unix::fs::symlink, process::Command, sync::mpsc, time::Duration};
    use stilra_os::file_tree::Stage;

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icons-").unwrap();
    let pipe = stage.path().join("pipe.png");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let candidate = pipe.clone();
    let (send, receive) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        send.send(crate::load::load(&candidate, 16).is_none())
            .unwrap();
    });
    let result = receive.recv_timeout(Duration::from_secs(3));
    if result.is_err() {
        drop(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(pipe)
                .unwrap(),
        );
    }

    worker.join().unwrap();
    assert!(result.unwrap());

    let theme = stage.path().join("fixture");
    let apps = theme.join("16x16/apps");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        theme.join("index.theme"),
        "[Icon Theme]\nDirectories=16x16/apps\n[16x16/apps]\nSize=16\n",
    )
    .unwrap();
    let icon = stage.path().join("original");
    let bytes = b"P3\n1 1\n255\n255 0 0\n";
    fs::write(&icon, bytes).unwrap();
    symlink(icon, apps.join("linked.png")).unwrap();
    let mut oversized = bytes.to_vec();
    oversized.resize((4 << 20) + 1, b' ');
    fs::write(apps.join("oversized.png"), oversized).unwrap();
    let mut lookup = super::IconLookup(Resolver {
        themes: crate::themes::Themes::with_chain(
            crate::theme::chain(&["fixture"], &[stage.path().to_path_buf()]),
            vec![],
        ),
        applications: (Desktop::NONE.applications)(),
    });
    assert!(lookup.named("oversized", 16, 1).is_none());
    assert_eq!(lookup.named("linked", 16, 1).unwrap().side, 16);
}

#[test]
fn batched_named_icons_match_one_at_a_time() {
    use std::fs;
    use stilra_os::file_tree::Stage;

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-batch-").unwrap();
    let apps = stage.path().join("theme/16/apps");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        stage.path().join("theme/index.theme"),
        "[Icon Theme]\nDirectories=16/apps\n[16/apps]\nSize=16\n",
    )
    .unwrap();
    fs::write(apps.join("broken.png"), []).unwrap();
    fs::write(apps.join("broken.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"><rect width="1" height="1" fill="#00ff00"/></svg>"##,
    ).unwrap();
    for name in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"] {
        fs::write(apps.join(format!("{name}.svg")),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2" viewBox="0 0 2 2"><rect width="1" height="2" fill="#ff0000"/></svg>"##,
        ).unwrap();
    }
    let themes = || {
        crate::themes::Themes::with_chain(
            crate::theme::chain(&["theme"], &[stage.path().to_path_buf()]),
            Vec::new(),
        )
    };
    let wanted = [
        ("a", 16),
        ("broken", 16),
        ("none", 16),
        ("b", 24),
        ("c", 16),
        ("none", 32),
        ("d", 48),
        ("e", 16),
        ("a", 16),
        ("f", 16),
        ("g", 16),
        ("h", 16),
        ("i", 16),
        ("j", 16),
        ("k", 16),
        ("l", 16),
        ("l", 32),
    ];

    let mut single = themes();
    let one: Vec<_> = wanted
        .iter()
        .map(|&(name, side)| single.named(name, side))
        .collect();
    let all = themes().named_all(&wanted);

    assert_eq!(format!("{one:?}"), format!("{all:?}"));
    assert_eq!(all.iter().flatten().count(), 15);
}

#[test]
fn named_rejects_absolute_and_traversal_paths() {
    let mut lookup = super::IconLookup(Resolver {
        themes: crate::themes::Themes::with_chain(Vec::new(), Vec::new()),
        applications: (Desktop::NONE.applications)(),
    });
    assert!(lookup.named("/etc/passwd", 16, 1).is_none());
    assert!(lookup.named("../secret", 16, 1).is_none());
}

#[test]
fn queue_completion_publishes_the_last_miss_without_an_extra_load() {
    let stage =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".last-icon-").unwrap();
    let open = || {
        let mut disk = crate::disk::Disk::open_in(stage.path(), &["test"], &[], &[]).unwrap();
        disk.adopt(&[]);
        disk
    };
    let mut themes = crate::themes::Themes::with_chain(vec![], vec![]);
    themes.set_test_disk(open());
    let mut icons = crate::Icons {
        resolver: Some(Resolver {
            themes,
            applications: (Desktop::NONE.applications)(),
        }),
        ..Default::default()
    };
    assert!(!icons.ready("missing", 16, true));
    while icons.has_pending() {
        icons.load_next();
    }

    drop(icons); // Drain the production background writer on shutdown.
    assert!(matches!(
        open().get(&crate::disk::key("missing", 16, 1, true)),
        crate::disk::Cached::Missing
    ));
}

#[test]
fn explicit_theme_load_materializes_the_lazy_chain() {
    let mut lookup = super::IconLookup::new(Desktop::NONE);
    assert!(!lookup.0.themes.is_read());
    let count = lookup.load_themes();
    assert!(lookup.0.themes.is_read());
    assert_eq!(lookup.0.themes.parts().0.len(), count);
}
