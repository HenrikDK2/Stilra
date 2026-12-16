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
        "[Icon Theme]\nDirectories=16/apps\n[16/apps]\nSize=16\n",
    )
    .unwrap();
    fs::write(apps.join("sample.png"), []).unwrap();
    fs::write(apps.join("sample.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"><rect width="1" height="1" fill="#ff0000"/></svg>"##,
    ).unwrap();
    fs::write(apps.join("empty.png"), []).unwrap();
    let mut lookup = super::IconLookup(Resolver {
        themes: crate::themes::Themes::with_chain(
            crate::theme::chain(&["theme"], &[stage.path().to_path_buf()]),
            Vec::new(),
        ),
        applications: (Desktop::NONE.applications)(),
    });

    let raster = lookup.named("sample", 16, 1).unwrap();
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
