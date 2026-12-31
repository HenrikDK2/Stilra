#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use crate::{
    options::Settings,
    prepare::{Finished, Job, Reply, Shown, Work, perform},
};
use stilra_image::{Mode, Pictures, Playlist};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("stilra-{label}-{}-{seq}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn stash_round_trips_exact_pixels_and_drops_on_mismatch_or_discard() {
    let dir = TempDir::new("wallpaper-stash");
    let mut stash = Stash::in_dir(dir.path().to_path_buf());
    let expected: Vec<u32> = (0..(CHUNK_PIXELS as u32 + 19))
        .map(|i| 0xff00_0000 | (i.wrapping_mul(2654435761) & 0x00ff_ffff))
        .collect();
    let size = (expected.len(), 1);

    stash.save(1, 2, size, &expected);
    let restored = stash.take(1, 2, size).expect("stashed pixels");
    assert_eq!(restored, expected);
    assert_eq!(restored.capacity(), expected.len());
    assert!(stash.take(1, 2, size).is_none(), "take consumes the entry");

    stash.save(1, 2, size, &expected);
    assert!(stash.take(1, 3, size).is_none(), "stale generation dropped");

    stash.save(1, 2, size, &expected);
    assert!(stash.take(1, 2, (1, 1)).is_none(), "wrong size dropped");

    stash.save(1, 2, size, &expected);
    stash.discard(1);
    assert!(stash.take(1, 2, size).is_none(), "discard frees the entry");
}

#[test]
fn reload_restores_stashed_pixels_even_after_source_file_changes() {
    let dir = TempDir::new("wallpaper-reload-stash");
    let first = dir.join("01.ppm");
    let second = dir.join("02.ppm");
    fs::write(&first, b"P3 1 1 255 200 10 20").unwrap();
    fs::write(&second, b"P3 1 1 255 10 20 200").unwrap();

    let settings = Settings {
        path: Some(dir.path().to_path_buf()),
        mode: Mode::Fill,
        sorted: true,
        ..Settings::defaults()
    };
    let mut pictures = Pictures::default();
    let mut stash = Stash::in_dir(dir.join("cache"));

    let Reply::Image(first_ready) = perform(
        &mut pictures,
        &mut stash,
        Work::Image(Job {
            compositor: None,
            id: 5,
            generation: 1,
            size: (4, 3),
            settings: settings.clone(),
            playlist: None,
            resume: None,
            reload: false,
            preview_later: true,
            shared: false,
        }),
    ) else {
        panic!("expected first image");
    };

    let first_pixels = first_ready.pixels.unwrap();
    assert_eq!(first_pixels.capacity(), 12);
    assert_eq!(first_pixels[0], 0xffc8_0a14);

    let Reply::Preview { .. } = perform(
        &mut pictures,
        &mut stash,
        Work::Finish(Finished {
            compositor: None,
            id: 5,
            generation: 1,
            shown: Shown {
                size: (4, 3),
                pixels: first_pixels.clone(),
                preview: true,
                stash: true,
            },
        }),
    ) else {
        panic!("expected preview reply");
    };

    // Overwrite the first file on disk before the next transition prefetches.
    fs::write(&first, b"P3 1 1 255 0 255 0").unwrap();

    let Reply::Image(second_ready) = perform(
        &mut pictures,
        &mut stash,
        Work::Image(Job {
            compositor: None,
            id: 5,
            generation: 1,
            size: (4, 3),
            settings,
            playlist: Some(first_ready.playlist),
            resume: None,
            reload: true,
            preview_later: false,
            shared: false,
        }),
    ) else {
        panic!("expected second image");
    };

    assert_eq!(second_ready.previous_pixels, Some(first_pixels));
    let second_pixels = second_ready.pixels.unwrap();
    assert_eq!(second_pixels.capacity(), 12);
    assert_eq!(second_pixels[0], 0xff0a_14c8);
}

#[test]
fn missing_shown_path_without_stash_falls_back_cleanly_to_next() {
    let dir = TempDir::new("wallpaper-reload-missing");
    let first = dir.join("01.ppm");
    let second = dir.join("02.ppm");
    fs::write(&first, b"P3 1 1 255 200 10 20").unwrap();
    fs::write(&second, b"P3 1 1 255 10 20 200").unwrap();

    let settings = Settings {
        path: Some(dir.path().to_path_buf()),
        mode: Mode::Fill,
        sorted: true,
        ..Settings::defaults()
    };
    let mut pictures = Pictures::default();
    let mut playlist = Playlist::new(settings.path.as_deref(), Mode::Fill, 0, true);
    let first_pixels = playlist
        .next((2, 2), None, &mut pictures, false, |_, _| {})
        .unwrap();
    assert_eq!(first_pixels[0], 0xffc8_0a14);

    // No stash exists and the shown source file was removed.
    fs::remove_file(&first).unwrap();
    let mut stash = Stash::default();

    let Reply::Image(ready) = perform(
        &mut pictures,
        &mut stash,
        Work::Image(Job {
            compositor: None,
            id: 9,
            generation: 1,
            size: (2, 2),
            settings,
            playlist: Some(playlist),
            resume: None,
            reload: true,
            preview_later: false,
            shared: false,
        }),
    ) else {
        panic!("expected image reply");
    };

    assert!(ready.previous_pixels.is_none());
    let next = ready.pixels.unwrap();
    assert_eq!(next, vec![0xff0a_14c8; 4]);
}

#[test]
fn reload_without_stash_redecodes_intact_shown_file() {
    let dir = TempDir::new("wallpaper-reload-fallback");
    let first = dir.join("01.ppm");
    let second = dir.join("02.ppm");
    fs::write(&first, b"P3 1 1 255 200 10 20").unwrap();
    fs::write(&second, b"P3 1 1 255 10 20 200").unwrap();

    let settings = Settings {
        path: Some(dir.path().to_path_buf()),
        mode: Mode::Fill,
        sorted: true,
        ..Settings::defaults()
    };
    let mut pictures = Pictures::default();
    let mut playlist = Playlist::new(settings.path.as_deref(), Mode::Fill, 0, true);
    let first_pixels = playlist
        .next((2, 2), None, &mut pictures, false, |_, _| {})
        .unwrap();

    let mut stash = Stash::default();
    let Reply::Image(ready) = perform(
        &mut pictures,
        &mut stash,
        Work::Image(Job {
            compositor: None,
            id: 9,
            generation: 1,
            size: (2, 2),
            settings,
            playlist: Some(playlist),
            resume: None,
            reload: true,
            preview_later: false,
            shared: false,
        }),
    ) else {
        panic!("expected image reply");
    };

    assert_eq!(ready.previous_pixels, Some(first_pixels));
    assert_eq!(ready.pixels.unwrap(), vec![0xff0a_14c8; 4]);
}
