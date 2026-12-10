//! Fixtures of the app cases of group D: AppImage archives built with the real
//! `mksquashfs` / `mkdwarfs` of the dev shell, and a solid PNG for their icons.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use crate::files_b::solid_png;

/// One AppImage layout and the solid colour (`0xRRGGBB`) its icon must show.
pub const LAYOUTS: [(&str, u32); 10] = [
    ("a-gzip", 0xc91e1e),
    ("b-xz", 0x1ec91e),
    ("c-zstd", 0x1e1ec9),
    ("d-root-icon-key", 0xc9c91e),
    ("e-symlink-chain", 0xc91ec9),
    ("f-absolute-link", 0x1ec9c9),
    ("g-pixmaps", 0xfa3c8c),
    ("h-dwarfs", 0x7814f0),
    ("i-many-files", 0x14f078),
    ("j-lz4-no-diricon", 0x965a14),
];
const DESKTOP: &str = "[Desktop Entry]\nType=Application\nName=Game\nExec=game\nIcon=shadps4\n";
const ICONS: &str = "usr/share/icons/hicolor/256x256/apps";

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture folder");
    std::fs::write(path, bytes).expect("fixture file");
}

/// The tree an AppImage of layout `name` packs.
fn tree(root: &Path, name: &str, color: u32) {
    let png = solid_png(color);
    let link = |target: &str, at: &str| symlink(target, root.join(at)).expect("fixture link");

    match name {
        "d-root-icon-key" => {
            write(&root.join("game.desktop"), DESKTOP.as_bytes());
            write(&root.join("shadps4.png"), &png);
        }
        "e-symlink-chain" => {
            write(&root.join("opt/art/game.png"), &png);
            link("opt/art/game.png", "hop2");
            link("hop2", "hop1");
            link("hop1", ".DirIcon");
        }
        "f-absolute-link" => {
            write(&root.join("opt/art/game.png"), &png);
            link("/opt/art/game.png", ".DirIcon");
        }
        "g-pixmaps" | "j-lz4-no-diricon" => write(&root.join("usr/share/pixmaps/game.png"), &png),
        "i-many-files" => {
            write(&root.join(ICONS).join("game.png"), &png);
            let docs = root.join("usr/share/doc");
            std::fs::create_dir_all(&docs).expect("docs");

            for index in 0..40000 {
                let file = format!("a-rather-long-documentation-file-name-{index:06}.txt");
                std::fs::write(docs.join(file), b"").expect("doc");
            }
        }
        _ => {
            write(&root.join("logo.png"), &png);
            link("logo.png", ".DirIcon");
        }
    }
}

/// A non-runnable ELF64 header and one null section entry, as the other fixtures use.
fn runtime_header() -> Vec<u8> {
    let mut out = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
    out.resize(16, 0);

    for (value, width) in [
        (2u64, 2),
        (62, 2),
        (1, 4),
        (0, 8),
        (0, 8),
        (64, 8),
        (0, 4),
        (64, 2),
        (0, 2),
        (0, 2),
        (64, 2),
        (1, 2),
        (0, 2),
    ] {
        out.extend_from_slice(&value.to_le_bytes()[..width]);
    }

    out.resize(out.len() + 64, 0);
    out
}

fn run(command: &mut Command) {
    let output = command.output().expect("start the archiver");
    assert!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Builds every [`LAYOUTS`] image in `folder`, packing from trees under `scratch`.
pub fn appimages(folder: &Path, scratch: &Path) {
    std::fs::create_dir_all(folder).expect("image folder");
    let header = runtime_header();

    for (name, color) in LAYOUTS {
        let root = scratch.join(name);
        std::fs::create_dir_all(&root).expect("tree");
        tree(&root, name, color);
        let image = folder.join(format!("{name}.AppImage"));

        if name == "h-dwarfs" {
            let stub = scratch.join("stub");
            std::fs::write(&stub, &header).expect("stub");
            run(Command::new("mkdwarfs")
                .arg("-i")
                .arg(&root)
                .arg("-o")
                .arg(&image)
                .arg("--header")
                .arg(&stub)
                .args(["-l", "1"]));
        } else {
            let comp = match name {
                "b-xz" => "xz",
                "c-zstd" => "zstd",
                "j-lz4-no-diricon" => "lz4",
                _ => "gzip",
            };
            run(Command::new("mksquashfs")
                .arg(&root)
                .arg(&image)
                .args(["-offset", &header.len().to_string(), "-noappend"])
                .args(["-processors", "1", "-quiet", "-no-progress", "-comp", comp]));
            let mut bytes = std::fs::read(&image).expect("image");
            bytes[..header.len()].copy_from_slice(&header);
            std::fs::write(&image, bytes).expect("image header");
        }

        // A download that was never made executable must still show its icon.
        let mode = if name == "c-zstd" { 0o644 } else { 0o755 };
        std::fs::set_permissions(&image, std::fs::Permissions::from_mode(mode)).expect("mode");
    }
}
