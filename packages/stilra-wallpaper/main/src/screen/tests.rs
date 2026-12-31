#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use stilra_image::Mode;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct SlidesDir(PathBuf);

impl SlidesDir {
    fn two_slides(label: &str) -> Self {
        let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "stilra-screen-{label}-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("01.ppm"), b"P3 1 1 255 255 0 0").unwrap();
        fs::write(path.join("02.ppm"), b"P3 1 1 255 0 0 255").unwrap();
        Self(path)
    }

    fn playlist(&self) -> Playlist {
        Playlist::new(Some(&self.0), Mode::Fill, 0, true)
    }
}

impl Drop for SlidesDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn rotating_fade_releases_current_buffer_while_idle() {
    let slides = SlidesDir::two_slides("idle-release");
    let mut screen = Screen {
        playlist: Some(slides.playlist()),
        next: Some(vec![0xffff_0000; 1024]),
        prefetch_lead: crate::MIN_PREFETCH_LEAD_NS,
        ..Screen::default()
    };

    let interval = 10 * crate::MIN_PREFETCH_LEAD_NS;
    let released = screen.finish_transition(5_000, Effect::Fade, 600_000_000, interval);

    assert_eq!(released.as_deref(), Some(&vec![0xffff_0000; 1024][..]));
    assert!(screen.reload, "next prefetch must restore shown pixels");
    assert!(!screen.needs_first(), "screen remains marked as shown");
    let idle = screen
        .current
        .as_ref()
        .expect("shown marker kept after first paint");
    assert_eq!(idle.len(), 0);
    assert_eq!(
        idle.capacity(),
        0,
        "idle screen retains zero decoded pixel bytes"
    );
    assert_eq!(screen.deadline, 5_000 + interval);
    let prefetch_at = screen.deadline - screen.prefetch_lead;
    assert_eq!(
        screen.wake_time(5_000, prefetch_at, interval),
        Some(prefetch_at)
    );
    assert!(!screen.needs_job(5_000, prefetch_at, interval));
    assert!(screen.needs_job(prefetch_at, prefetch_at, interval));
}

#[test]
fn short_interval_slideshow_keeps_current_pixels_without_reloading() {
    let slides = SlidesDir::two_slides("short-interval");
    let mut screen = Screen {
        playlist: Some(slides.playlist()),
        next: Some(vec![0xff00_ff00; 64]),
        prefetch_lead: crate::MIN_PREFETCH_LEAD_NS,
        ..Screen::default()
    };

    let short_interval = 700_000_000;
    let released = screen.finish_transition(1_000, Effect::Slide, 300_000_000, short_interval);

    assert!(released.is_none());
    assert!(!screen.reload);
    assert_eq!(screen.current.as_deref(), Some(&vec![0xff00_ff00; 64][..]));
}

#[test]
fn reset_clears_reload_and_bumps_generation() {
    let slides = SlidesDir::two_slides("reset");
    let mut screen = Screen {
        generation: 4,
        playlist: Some(slides.playlist()),
        next: Some(vec![0xff11_2233; 16]),
        ..Screen::default()
    };

    let interval = 5 * crate::MIN_PREFETCH_LEAD_NS;
    let _ = screen.finish_transition(0, Effect::Fade, 600_000_000, interval);
    assert!(screen.reload);

    screen.reset();
    assert_eq!(screen.generation, 5);
    assert!(!screen.reload);
    assert!(screen.current.is_none());
    assert!(screen.next.is_none());
}
