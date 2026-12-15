//! Icon extraction over real ISO 9660, SquashFS and DwarFS images built with the packaged tools.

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

#[derive(Clone, Copy, Debug)]
enum Format {
    Dwarfs,
    Squashfs,
    Iso,
}

fn image(name: &str, format: Format, files: &[(&str, &str)], links: &[(&str, &str)]) -> fs::File {
    let base = std::env::temp_dir().join(format!("appimage-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let root = base.join("root");
    fs::create_dir_all(&root).unwrap();
    tree(&root, files, links);
    let out = base.join("out");
    let header = base.join("header");
    let mut prefix = runtime();
    if matches!(format, Format::Iso) {
        prefix[10] = 1;
    }
    fs::write(&header, &prefix).unwrap();

    let status = match format {
        Format::Iso => Command::new("bsdtar")
            .arg("-cf")
            .arg(&out)
            .args(["--format", "iso9660", "-C"])
            .arg(&root)
            .arg(".")
            .output(),
        Format::Dwarfs => Command::new("mkdwarfs")
            .args(["-i"])
            .arg(&root)
            .arg("-o")
            .arg(&out)
            .arg("--header")
            .arg(&header)
            .args(["-l", "1"])
            .output(),
        Format::Squashfs => Command::new("mksquashfs")
            .arg(&root)
            .arg(&out)
            .args(["-offset", "128", "-noappend", "-quiet", "-no-progress"])
            .output(),
    };
    assert!(status.unwrap().status.success());

    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(out)
        .unwrap();
    if !matches!(format, Format::Dwarfs) {
        use std::os::unix::fs::FileExt;
        file.write_all_at(&prefix, 0).unwrap();
    }

    file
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
        let file = image(name, Format::Squashfs, files, links);
        let icon = read_app_image_icon(&file, 1 << 20);
        // A link out of the archive is never followed; the root image is the fallback.
        assert_eq!(icon.as_deref(), Some(PNG), "{name}");
    }
}

#[test]
fn dwarfs_layouts() {
    let file = image(
        "dwarfs",
        Format::Dwarfs,
        &[("logo.png", "")],
        &[(".DirIcon", "logo.png")],
    );
    assert!(read_app_image_icon(&file, 1 << 20).is_some());
    let file = image(
        "dwarfs-pix",
        Format::Dwarfs,
        &[("usr/share/pixmaps/game.png", "")],
        &[],
    );
    assert!(read_app_image_icon(&file, 1 << 20).is_some());
}

fn desktop_icons(format: Format) {
    let checked = |name: &str, files: Pairs, links: Pairs, expected: Option<&[u8]>| {
        let file = image(&format!("{name}-{format:?}"), format, files, links);
        assert_eq!(
            read_app_image_icon(&file, 1 << 20).as_deref(),
            expected,
            "{name}"
        );
    };
    checked(
        "dir-icon",
        &[
            ("game.desktop", "[Desktop Entry]\nIcon=other\n"),
            ("other.png", "<svg/>"),
            ("art/game.png", ""),
        ],
        &[(".DirIcon", "art/game.png")],
        Some(PNG),
    );
    checked(
        "installed-entry",
        &[
            (
                "usr/share/applications/game.desktop",
                "[Desktop Action Edit]\nIcon=other\n[Desktop Entry]\nIcon=/usr/share/icons/hicolor/128x128/apps/game.png\n",
            ),
            ("usr/share/icons/hicolor/128x128/apps/game.png", ""),
            ("other.png", "<svg/>"),
        ],
        &[("game.desktop", "usr/share/applications/game.desktop")],
        Some(PNG),
    );
    checked(
        "named",
        &[
            ("game.desktop", "[Desktop Entry]\nIcon=game.png\n"),
            ("usr/share/pixmaps/game.png", ""),
            ("other.png", "<svg/>"),
        ],
        &[],
        Some(PNG),
    );
    checked(
        "escape-key",
        &[
            ("game.desktop", "[Desktop Entry]\nIcon=../../game.png\n"),
            ("game.png", ""),
        ],
        &[],
        None,
    );
    checked(
        "cycle",
        &[
            ("game.desktop", "[Desktop Entry]\nIcon=missing\n"),
            ("other.png", ""),
        ],
        &[(".DirIcon", "loop.png"), ("loop.png", ".DirIcon")],
        None,
    );
}

#[test]
fn squashfs_desktop_icons() {
    desktop_icons(Format::Squashfs);
}

#[test]
fn dwarfs_desktop_icons() {
    desktop_icons(Format::Dwarfs);
}

#[test]
fn iso_desktop_icons() {
    desktop_icons(Format::Iso);
}

#[test]
fn iso_requires_both_markers() {
    use std::os::unix::fs::FileExt;
    let file = image("iso-marker", Format::Iso, &[(".DirIcon", "")], &[]);
    assert_eq!(read_app_image_icon(&file, 1 << 20).as_deref(), Some(PNG));
    for index in [8, 32769] {
        let mut original = [0];
        file.read_exact_at(&mut original, index).unwrap();
        file.write_all_at(&[0], index).unwrap();
        assert_eq!(read_app_image_icon(&file, 1 << 20), None);
        file.write_all_at(&original, index).unwrap();
    }
}
