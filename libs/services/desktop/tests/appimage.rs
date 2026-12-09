//! Icon extraction over real SquashFS and DwarFS images built with the packaged tools.

use std::{fs, path::Path, process::Command};

use stilra_desktop::read_app_image_icon;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfixture";

type Pairs = &'static [(&'static str, &'static str)];

fn runtime() -> Vec<u8> {
    let mut header = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
    header.resize(128, 0);

    header
}

fn tree(dir: &Path, files: &[(&str, &str)], links: &[(&str, &str)]) {
    for (path, content) in files {
        let full = dir.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(
            full,
            if content.is_empty() {
                PNG
            } else {
                content.as_bytes()
            },
        )
        .unwrap();
    }

    for (path, target) in links {
        std::os::unix::fs::symlink(target, dir.join(path)).unwrap();
    }
}

fn image(name: &str, dwarfs: bool, files: &[(&str, &str)], links: &[(&str, &str)]) -> fs::File {
    let base = std::env::temp_dir().join(format!("appimage-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let root = base.join("root");
    fs::create_dir_all(&root).unwrap();
    tree(&root, files, links);
    let out = base.join("out");
    let header = base.join("header");
    fs::write(&header, runtime()).unwrap();

    let status = if dwarfs {
        Command::new("mkdwarfs")
            .args(["-i"])
            .arg(&root)
            .arg("-o")
            .arg(&out)
            .arg("--header")
            .arg(&header)
            .args(["-l", "1"])
            .output()
    } else {
        Command::new("mksquashfs")
            .arg(&root)
            .arg(&out)
            .args(["-offset", "128", "-noappend", "-quiet", "-no-progress"])
            .output()
    };
    assert!(status.unwrap().status.success());

    if !dwarfs {
        use std::os::unix::fs::FileExt;
        fs::OpenOptions::new()
            .write(true)
            .open(&out)
            .unwrap()
            .write_all_at(&runtime(), 0)
            .unwrap();
    }

    fs::File::open(out).unwrap()
}

#[test]
fn squashfs_layouts() {
    let cases: [(&str, Pairs, Pairs); 4] = [
        ("pixmaps", &[("usr/share/pixmaps/game.png", "")], &[]),
        (
            "root-key",
            &[
                ("game.desktop", "[Desktop Entry]\nIcon=shad\n"),
                ("shad.png", ""),
                ("a.png", "x"),
            ],
            &[],
        ),
        (
            "abs",
            &[("usr/share/icons/hicolor/64x64/apps/g.png", "")],
            &[(".DirIcon", "/usr/share/icons/hicolor/64x64/apps/g.png")],
        ),
        (
            "escape",
            &[("a.png", "")],
            &[(".DirIcon", "../../etc/passwd")],
        ),
    ];

    for (name, files, links) in cases {
        let file = image(name, false, files, links);
        let icon = read_app_image_icon(&file, 1 << 20);
        // A link out of the archive is never followed; the root image is the fallback.
        assert_eq!(icon.as_deref(), Some(PNG), "{name}");
    }
}

#[test]
fn dwarfs_layouts() {
    let file = image(
        "dwarfs",
        true,
        &[("logo.png", "")],
        &[(".DirIcon", "logo.png")],
    );
    assert!(read_app_image_icon(&file, 1 << 20).is_some());
    let file = image(
        "dwarfs-pix",
        true,
        &[("usr/share/pixmaps/game.png", "")],
        &[],
    );
    assert!(read_app_image_icon(&file, 1 << 20).is_some());
}
