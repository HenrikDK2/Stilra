use super::*;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};
use stilra_image_api::Image;
use stilra_image_encode::Png;
use stilra_os_files::file_tree::Stage;

fn stage() -> Stage {
    Stage::with_prefix(&std::env::temp_dir(), ".native-art-").unwrap()
}

fn png(color: u32) -> Vec<u8> {
    Png::encode(&Image {
        width: 32,
        height: 32,
        pixels: vec![color; 1024],
    })
    .unwrap()
}

// Minimal ELF64 little-endian fixture with a section name table and a single
// read-only data section. It contains no code.
fn executable(data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 288];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    for (at, value) in [
        (16, 3),
        (20, 1),
        (24, 1),
        (40, 64),
        (52, 64),
        (58, 64),
        (60, 3),
        (62, 1),
        (132, 3),
        (153, 1),
        (160, 9),
        (192, 1),
        (196, 1),
        (200, 2),
    ] {
        bytes[at] = value;
    }
    bytes[216..224].copy_from_slice(&288u64.to_le_bytes());
    bytes[224..232].copy_from_slice(&(data.len() as u64).to_le_bytes());
    bytes[256..265].copy_from_slice(b"\0.rodata\0");
    bytes.extend_from_slice(data);
    bytes
}

fn read(path: &Path) -> Option<Program> {
    Artwork::default().program(path, (32, 32), Limits::default(), false, || false)
}

#[test]
fn sparse_pie_chooses_only_the_title_associated_png() {
    let dir = stage();
    let path = dir.path().join("sample-app");
    let mut data = b"theme.png".to_vec();
    data.extend(png(0xff0000ff));
    data.extend(b"\0Sample App");
    data.extend(png(0xff00ff00));
    data.extend(b"\0other");
    data.extend(png(0xffff0000));
    fs::write(&path, executable(&data)).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(5 << 30)
        .unwrap();
    let program = read(&path).unwrap();
    assert_eq!(program.description, "Linux executable");
    assert_eq!(program.tile.unwrap().pixels[0], 0xff00ff00);
    for limits in [
        Limits {
            bytes: 64,
            ..Limits::default()
        },
        Limits {
            pixels: 512,
            ..Limits::default()
        },
    ] {
        assert!(
            Artwork::default()
                .program(&path, (32, 32), limits, false, || false)
                .unwrap()
                .tile
                .is_none()
        );
    }
    assert!(
        Artwork::default()
            .program(&path, (32, 32), Limits::default(), false, || true)
            .is_none()
    );
}

#[test]
fn bad_or_ambiguous_embedded_data_preserves_program_classification() {
    let dir = stage();
    let path = dir.path().join("sample");
    let mut data = b"\0Sample".to_vec();
    data.extend(png(0xffffffff));
    let mut bad_crc = data.clone();
    *bad_crc.last_mut().unwrap() ^= 1;
    let mut wrong_flags = executable(&data);
    wrong_flags[200] = 6;
    let mut bad_offset = executable(&data);
    bad_offset[216..224].fill(0xff);
    let mut transparent = b"Sample".to_vec();
    transparent.extend(png(0));
    for contents in [
        executable(&data.repeat(2)),
        executable(&bad_crc),
        executable(&transparent),
        executable(&data[..data.len() - 1]),
        executable(&data[7..]),
        wrong_flags,
        bad_offset,
    ] {
        fs::write(&path, contents).unwrap();
        assert!(read(&path).unwrap().tile.is_none());
    }
}

#[test]
fn classification_uses_header_and_script_permissions_without_following_links() {
    let dir = stage();
    let path = dir.path().join("tool");
    assert!(native_candidate(&path));
    assert!(!native_candidate(Path::new("notes.txt")));
    fs::write(&path, b"#!/usr/bin/env python3\n").unwrap();
    assert!(read(&path).is_none());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(read(&path).unwrap().description, "Executable script");
    let link = dir.path().join("link");
    symlink(&path, &link).unwrap();
    assert!(read(&link).is_none());
    for bytes in [
        b"\x7fELF".as_slice(),
        b"text",
        b"#!",
        b"#!\n/bin/sh",
        b"#!not-a-path",
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(read(&path).is_none());
    }
    let mut library = executable(&[]);
    library[24] = 0;
    fs::write(&path, library).unwrap();
    assert!(read(&path).is_none());
    let mut app_image = executable(&[]);
    app_image[8..11].copy_from_slice(b"AI\x02");
    fs::write(&path, app_image).unwrap();
    assert_eq!(read(&path).unwrap().description, "AppImage");
}

#[test]
fn local_assets_must_match_the_program_and_cannot_redirect_reads() {
    let dir = stage();
    let path = dir.path().join("sample");
    fs::write(&path, executable(&[])).unwrap();
    let icon = dir.path().join("sibling.png");
    fs::write(&icon, png(0xffff0000)).unwrap();
    let sidecar = path.with_added_extension("png");
    symlink(&icon, &sidecar).unwrap();
    assert!(read(&path).unwrap().tile.is_none());
    for (command, image, expected) in [
        ("other", "sibling.png", false),
        ("sample", icon.to_str().unwrap(), false),
        ("./sample", "sibling.png", true),
    ] {
        let desktop = format!("[Desktop Entry]\nType=Application\nExec={command}\nIcon={image}\n");
        fs::write(path.with_added_extension("desktop"), desktop).unwrap();
        assert_eq!(read(&path).unwrap().tile.is_some(), expected);
    }
    fs::remove_file(&sidecar).unwrap();
    fs::write(&sidecar, png(0xff00ff00)).unwrap();
    assert_eq!(read(&path).unwrap().tile.unwrap().pixels[0], 0xff00ff00);
}

#[test]
fn big_endian_elf32_needs_a_complete_executable_header() {
    let mut bytes = [0u8; 52];
    bytes[..7].copy_from_slice(b"\x7fELF\x01\x02\x01");
    bytes[17] = 2;
    bytes[23] = 1;
    bytes[27] = 1;
    bytes[41] = 52;
    assert!(elf::Elf::parse(&bytes).is_some());
    for end in 0..52 {
        assert!(elf::Elf::parse(&bytes[..end]).is_none());
    }
    bytes[17] = 1;
    assert!(elf::Elf::parse(&bytes).is_none());
    assert!(!native_candidate(Path::new("regular.AppImage")));
    assert!(!native_candidate(Path::new("other.desktop")));
}

#[test]
fn shared_lookup_keeps_the_same_identity_across_search_listing_and_properties() {
    use crate::program_artwork::{Access, Lookup};
    let temp = stage();
    let path = temp.path().join("sample-app");
    fs::write(&path, executable(&[])).unwrap();
    let mut lookup = Lookup::default();
    let modes = || [Access::Local, Access::Listing(None), Access::Explicit];
    for access in modes() {
        let preview = lookup
            .lookup(&path, (32, 32), Limits::default(), access, || false)
            .unwrap();
        assert!(preview.program);
        assert!(preview.tile.is_none());
    }
    let bytes = Png::encode(&Image {
        width: 512,
        height: 128,
        pixels: vec![0xffaabbcc; 512 * 128],
    })
    .unwrap();
    fs::write(path.with_added_extension("png"), bytes).unwrap();
    for access in modes() {
        let preview = lookup
            .lookup(&path, (32, 32), Limits::default(), access, || false)
            .unwrap();
        assert!(preview.program);
        let tile = preview.tile.unwrap();
        assert_eq!(tile.size, (32, 32));
        assert_eq!(&tile.pixels[..32 * 12], &[0; 32 * 12]);
        assert_eq!(&tile.pixels[32 * 12..32 * 20], &[0xffaabbcc; 32 * 8]);
        assert_eq!(&tile.pixels[32 * 20..], &[0; 32 * 12]);
    }
    let trash = temp.path().join(".Trash");
    fs::create_dir(&trash).unwrap();
    let path = trash.join("sample-app");
    fs::write(&path, executable(&[])).unwrap();
    assert!(
        lookup
            .lookup(&path, (32, 32), Limits::default(), Access::Local, || false)
            .is_none()
    );
}
