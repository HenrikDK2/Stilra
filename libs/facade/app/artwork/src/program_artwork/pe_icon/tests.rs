use std::{fs::File, os::unix::fs::FileExt};

use stilra_image_api::Image;
use stilra_image_encode::Png;
use stilra_os_files::file_tree::Stage;

use super::read_icon;
use crate::program_artwork::{Limits, read};

// A small PE header and resource section only. The optional installer overlay
// is a sparse hole. No code section or executable permissions are required.
const RAW: usize = 0x400;
const RVA: u32 = 0x1000;
const DIRECTORY: u32 = 1 << 31;
const COLOR: u32 = 0xff6282ad;

fn word(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn number(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn directory(section: &mut [u8], at: usize, rows: &[(u32, u32)]) {
    let named = rows.iter().filter(|(key, _)| key & DIRECTORY != 0).count();
    word(section, at + 12, named as u16);
    word(section, at + 14, (rows.len() - named) as u16);
    for (index, &(key, target)) in rows.iter().enumerate() {
        number(section, at + 16 + index * 8, key);
        number(section, at + 20 + index * 8, target);
    }
}

fn leaf(section: &mut [u8], at: usize, offset: usize, payload: &[u8]) {
    number(section, at, RVA + offset as u32);
    number(section, at + 4, payload.len() as u32);
    section[offset..offset + payload.len()].copy_from_slice(payload);
}

fn png(color: u32) -> Vec<u8> {
    Png::encode(&Image {
        width: 16,
        height: 16,
        pixels: vec![color; 256],
    })
    .unwrap()
}

fn fixture(named: bool, pe64: bool) -> Vec<u8> {
    let mut bytes = vec![0; RAW + 4096];
    bytes[..2].copy_from_slice(b"MZ");
    number(&mut bytes, 60, 128);
    bytes[128..132].copy_from_slice(b"PE\0\0");
    word(&mut bytes, 134, 1);
    word(&mut bytes, 148, 240);
    word(&mut bytes, 152, if pe64 { 0x20b } else { 0x10b });
    let dirs = 152 + if pe64 { 112 } else { 96 };
    number(&mut bytes, dirs - 4, 16);
    number(&mut bytes, dirs + 16, RVA);
    number(&mut bytes, dirs + 20, 4096);
    let section = 152 + 240;
    number(&mut bytes, section + 8, 4096);
    number(&mut bytes, section + 12, RVA);
    number(&mut bytes, section + 16, 4096);
    number(&mut bytes, section + 20, RAW as u32);
    let data = &mut bytes[RAW..];
    let group = if named { DIRECTORY | 320 } else { 1 };
    directory(data, 0, &[(3, DIRECTORY | 32), (14, DIRECTORY | 64)]);
    directory(data, 32, &[(1, DIRECTORY | 96), (2, DIRECTORY | 128)]);
    directory(data, 64, &[(group, DIRECTORY | 160)]);
    directory(data, 96, &[(0, 192)]);
    directory(data, 128, &[(0, 208), (1033, 224)]);
    directory(data, 160, &[(1033, 240)]);
    word(data, 320, 8);
    for (i, c) in "MAINICON".encode_utf16().enumerate() {
        word(data, 322 + i * 2, c);
    }
    let image = png(COLOR);
    leaf(data, 192, 400, b"bad");
    leaf(data, 208, 512, &png(0xff0000ff));
    leaf(data, 224, 2048, &image);
    let mut group = [0; 34];
    word(&mut group, 2, 1);
    word(&mut group, 4, 2);
    for (at, side, id, len) in [(6, 32, 1, 3), (20, 16, 2, image.len())] {
        group[at..at + 2].fill(side);
        word(&mut group, at + 4, 1);
        word(&mut group, at + 6, 32);
        number(&mut group, at + 8, len as u32);
        word(&mut group, at + 12, id);
    }
    leaf(data, 240, 256, &group);
    bytes
}

#[test]
fn named_and_numeric_groups_use_matching_language_and_skip_broken_best_image() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".pe-icon-").unwrap();
    let path = dir.path().join("Setup.EXE");
    for (named, pe64) in [(true, false), (false, true)] {
        let file = File::create(&path).unwrap();
        file.write_all_at(&fixture(named, pe64), 0).unwrap();
        file.set_len(160_000_000).unwrap();
        let limits = Limits {
            bytes: 4096,
            disk: 0,
            ..Limits::default()
        };
        for size in [(16, 16), (32, 32), (144, 144)] {
            let (tile, _) = read(&path, size, limits, None, || false).unwrap();
            assert_eq!(tile.source_pixels(), 256);
            assert_eq!(tile.pixels[tile.pixels.len() / 2], COLOR);
        }
        for limited in [
            Limits {
                bytes: 32,
                ..limits
            },
            Limits {
                pixels: 255,
                ..limits
            },
        ] {
            assert!(read(&path, (32, 32), limited, None, || false).is_none());
        }
    }
}

#[test]
fn missing_or_malformed_groups_recover_only_valid_icon_frames() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".pe-invalid-").unwrap();
    let path = dir.path().join("Setup.exe");
    let mut bytes = fixture(true, true);
    std::fs::write(&path, &bytes).unwrap();
    let file = File::open(&path).unwrap();
    let icon = |cancelled| {
        read_icon(
            &file,
            file.metadata().unwrap().len(),
            (16, 16),
            Limits::default(),
            &|| cancelled,
        )
    };
    assert!(icon(true).is_none());
    assert!(icon(false).is_some());
    number(&mut bytes, RAW + 64 + 20, DIRECTORY);
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(icon(false).unwrap().pixels[0], 0xff0000ff);
    word(&mut bytes, RAW + 14, 1);
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(icon(false).unwrap().pixels[0], 0xff0000ff);
    number(&mut bytes, RAW + 208, u32::MAX);
    number(&mut bytes, RAW + 224, u32::MAX);
    std::fs::write(&path, &bytes).unwrap();
    assert!(icon(false).is_none());
}

#[test]
fn padded_grid_icon_preserves_opaque_edges_and_skips_blank_frames() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".pe-grid-").unwrap();
    let path = dir.path().join("Setup.ExE");
    let mut bytes = fixture(true, true);
    leaf(&mut bytes[RAW..], 224, 2048, &png(0));
    std::fs::write(&path, bytes).unwrap();
    let (tile, _) = read(&path, (112, 104), Limits::default(), None, || false).unwrap();
    assert_eq!(tile.size, (112, 104));
    for row in tile.pixels.as_chunks::<112>().0 {
        assert_eq!(&row[..4], &[0; 4]);
        assert_eq!(&row[4..108], &[0xff0000ff; 104]);
        assert_eq!(&row[108..], &[0; 4]);
    }
}

#[test]
fn large_icon_index_resolves_high_ids_but_rejects_excessive_counts() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".pe-index-").unwrap();
    let path = dir.path().join("Program.dll");
    let mut bytes = fixture(false, true);
    bytes.resize(RAW + 8192, 0);
    number(&mut bytes, 152 + 112 + 20, 8192);
    number(&mut bytes, 152 + 240 + 16, 8192);
    let data = &mut bytes[RAW..];
    number(data, 20, DIRECTORY | 4096);
    let mut rows: Vec<_> = (1..=300).map(|id| (id, DIRECTORY | 96)).collect();
    rows.push((700, DIRECTORY | 128));
    directory(data, 4096, &rows);
    word(data, 256 + 20 + 12, 700);
    std::fs::write(&path, &bytes).unwrap();
    let preview = || read(&path, (16, 16), Limits::default(), None, || false);
    assert_eq!(preview().unwrap().0.pixels[0], COLOR);
    word(&mut bytes, RAW + 4096 + 14, u16::MAX);
    std::fs::write(&path, &bytes).unwrap();
    assert!(preview().is_none());
}

#[test]
fn unsorted_resource_ids_still_resolve_the_group_language() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".pe-unsorted-").unwrap();
    let path = dir.path().join("Program.exe");
    let mut bytes = fixture(true, false);
    directory(
        &mut bytes[RAW..],
        32,
        &[(2, DIRECTORY | 128), (1, DIRECTORY | 96)],
    );
    std::fs::write(&path, bytes).unwrap();
    let (tile, _) = read(&path, (16, 16), Limits::default(), None, || false).unwrap();
    assert_eq!(tile.pixels[0], COLOR);
}

#[test]
fn shared_worker_and_listing_agree_on_versioned_windows_art() {
    use crate::program_artwork::{Access, Lookup};
    use crate::result_artwork::{Artwork, Source, Worker};
    use std::{os::fd::AsFd, time::Duration};
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".pe-search-").unwrap();
    let path = dir.path().join("Installer.15.2.0.4683.ExE");
    std::fs::write(&path, fixture(true, true)).unwrap();
    let tile = Lookup::default()
        .lookup(
            &path,
            (64, 64),
            Limits::default(),
            Access::Listing(None),
            || false,
        )
        .unwrap()
        .tile
        .unwrap();
    let worker = Worker::start(32).unwrap();
    assert!(worker.request(Source::File(path.clone()), 2));
    assert!(stilra_sys::event::wait_readable(worker.as_fd(), Duration::from_secs(5)).unwrap());
    let mut received = false;
    worker
        .drain(|(source, scale, art)| {
            assert!(source == Source::File(path.clone()));
            assert_eq!(scale, 2);
            let Some(Artwork::Program(Some(icon))) = art else {
                panic!("expected a program icon")
            };
            assert_eq!(tile.size, icon.size);
            assert_eq!(tile.pixels, icon.pixels);
            received = true;
        })
        .unwrap();
    assert!(received);
}
