//! The image worker: decodes and scales each picture, then blurs it for the lock screen.

mod stash;
pub use stash::Stash;

use crate::options::Settings;
use std::path::PathBuf;
use stilra_app::profiling;
use stilra_image::{Image, Mode, Pictures, Playlist, shown, wallpaper::Preview};
use stilra_wlclient::monotonic_ns;

/// One serial queue, so a picture's preview and stash are answered before the next picture.
pub enum Work {
    Image(Job),
    Finish(Finished),
    /// Drop any stashed pixels for a reset or removed output.
    Discard(u32),
    /// Every output shows its picture or colour: free the decoded file.
    Forget,
}

pub enum Reply {
    Image(Ready),
    Preview {
        id: u32,
        generation: u64,
        preview: Option<Preview>,
    },
    Done,
}

/// Request for the image worker to prepare one screen's next image.
pub struct Job {
    pub compositor: Option<u32>,
    pub id: u32,
    pub generation: u64,
    pub size: (usize, usize),
    pub settings: Settings,
    pub playlist: Option<Playlist>,
    pub resume: Option<PathBuf>,
    /// Restore the currently shown slide before advancing the playlist.
    pub reload: bool,
    /// Login waits for the first picture, so its preview follows once it is shown.
    pub preview_later: bool,
    /// Another output still waits for its first picture, probably this one.
    pub shared: bool,
}

/// The worker's answer to a `Job`.
pub struct Ready {
    pub preparation_ns: u64,
    pub id: u32,
    pub generation: u64,
    pub playlist: Playlist,
    pub preview: Option<Preview>,
    pub preview_later: bool,
    pub previous_pixels: Option<Vec<u32>>,
    pub pixels: std::result::Result<Vec<u32>, String>,
}

/// A picture that is on screen and that nothing else draws from.
pub struct Shown {
    pub size: (usize, usize),
    pub pixels: Vec<u32>,
    /// Blur a lock-screen preview from these pixels.
    pub preview: bool,
    /// Save these pixels off-heap for the next animated transition.
    pub stash: bool,
}

/// A picture is on screen: blur its preview and/or stash its pixels off-heap.
pub struct Finished {
    pub compositor: Option<u32>,
    pub id: u32,
    pub generation: u64,
    pub shown: Shown,
}

/// A fast slideshow keeps its pixels for the next transition, so none are left to blur later.
pub fn preview_can_wait(interval: u64) -> bool {
    interval == 0 || interval > crate::MIN_PREFETCH_LEAD_NS
}

/// Start on the picture the first output will ask for while the compositor is still starting.
pub fn ahead(settings: &Settings) -> Pictures {
    match first_picture(settings, shown::latest) {
        Some(path) => Pictures::ahead(path),
        None => Pictures::default(),
    }
}

/// The configured file, or the slide a folder resumes on.
fn first_picture(settings: &Settings, latest: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    let path = settings.path.as_ref()?;

    if settings.mode == Mode::Solid {
        None
    } else if path.is_dir() {
        latest().filter(|shown| shown.starts_with(path))
    } else {
        Some(path.clone())
    }
}

/// Drop unused `Vec` slack so decoded image buffers carry no extra capacity.
fn trim_capacity(mut pixels: Vec<u32>) -> Vec<u32> {
    if pixels.capacity() > pixels.len() {
        pixels.shrink_to_fit();
    }

    pixels
}

pub fn perform(pictures: &mut Pictures, stash: &mut Stash, work: Work) -> Reply {
    match work {
        Work::Image(job) => Reply::Image(prepare_image(pictures, stash, job)),
        Work::Finish(finished) => finish(pictures, stash, finished),
        Work::Discard(id) => {
            stash.discard(id);
            Reply::Done
        }
        Work::Forget => {
            pictures.forget();
            Reply::Done
        }
    }
}

fn finish(pictures: &mut Pictures, stash: &mut Stash, finished: Finished) -> Reply {
    let Finished {
        compositor,
        id,
        generation,
        shown,
    } = finished;
    let (width, height) = shown.size;

    if shown.stash {
        stash.save(id, generation, shown.size, &shown.pixels);
    }

    if !shown.preview {
        return Reply::Done;
    }

    // Every output known at login has its picture by now.
    pictures.forget();
    let image = Image {
        width,
        height,
        pixels: shown.pixels,
    };
    let preview = compositor.and_then(|pid| Preview::prepare(pid, id, &image));
    profiling::phase("wallpaper:preview");

    Reply::Preview {
        id,
        generation,
        preview,
    }
}

fn prepare_image(pictures: &mut Pictures, stash: &mut Stash, job: Job) -> Ready {
    let started = monotonic_ns();
    profiling::phase("wallpaper:job");
    let settings = &job.settings;
    let mut playlist = job.playlist.unwrap_or_else(|| {
        Playlist::new(
            settings.path.as_deref(),
            settings.mode,
            settings.color,
            settings.sorted,
        )
    });
    let (width, height) = job.size;

    // Before `next` moves `last` on to the new file.
    let previous_pixels = job
        .reload
        .then(|| {
            profiling::stage(
                "service:wallpaper-reload",
                [job.generation, u64::from(job.id), 0],
                || {
                    stash
                        .take(job.id, job.generation, job.size)
                        .or_else(|| playlist.reload_last(width, height).map(trim_capacity))
                },
            )
        })
        .flatten();

    let pixels = profiling::stage(
        "service:wallpaper-prepare",
        [job.generation, u64::from(job.id), 0],
        || {
            playlist
                .next(job.size, job.resume, pictures, job.shared, |path, error| {
                    stilra_log::warn!("app", "wallpaper: {}: {error}", path.display());
                })
                .map_err(|error| error.to_string())
        },
    );
    profiling::phase("wallpaper:placed");

    let mut preview = None;
    let pixels = pixels.map(|pixels| {
        let pixels = trim_capacity(pixels);
        let image = Image {
            width,
            height,
            pixels,
        };
        preview = job
            .compositor
            .filter(|_| !job.preview_later)
            .and_then(|pid| Preview::prepare(pid, job.id, &image));
        image.pixels
    });

    Ready {
        preview,
        preview_later: job.preview_later,
        preparation_ns: monotonic_ns() - started,
        id: job.id,
        generation: job.generation,
        playlist,
        previous_pixels,
        pixels,
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn the_first_picture_is_answered_before_its_preview_is_blurred() {
    let mut pictures = Pictures::default();
    let mut stash = Stash::default();
    let job = |preview_later| {
        Work::Image(Job {
            compositor: Some(std::process::id()),
            id: 7,
            generation: 3,
            size: (64, 32),
            settings: Settings::defaults(),
            playlist: None,
            resume: None,
            reload: false,
            preview_later,
            shared: false,
        })
    };
    let Reply::Image(first) = perform(&mut pictures, &mut stash, job(true)) else {
        panic!("a picture job answers with a picture");
    };

    assert!(first.preview.is_none() && first.preview_later);
    let pixels = first.pixels.unwrap();

    let Reply::Preview { id, generation, .. } = perform(
        &mut pictures,
        &mut stash,
        Work::Finish(Finished {
            compositor: Some(std::process::id()),
            id: 7,
            generation: 3,
            shown: Shown {
                size: (64, 32),
                pixels,
                preview: true,
                stash: false,
            },
        }),
    ) else {
        panic!("a shown picture answers with its preview");
    };

    assert_eq!((id, generation), (7, 3));

    let Reply::Image(later) = perform(&mut pictures, &mut stash, job(false)) else {
        panic!("a picture job answers with a picture");
    };

    assert!(!later.preview_later);
}

#[test]
fn only_a_slideshow_too_fast_to_prefetch_blurs_first() {
    assert!(preview_can_wait(0));
    assert!(preview_can_wait(60 * crate::MIN_PREFETCH_LEAD_NS));
    assert!(!preview_can_wait(crate::MIN_PREFETCH_LEAD_NS));
}

#[test]
fn only_a_known_first_picture_is_decoded_ahead() {
    let mut settings = Settings::defaults();
    let none = || None;
    assert_eq!(first_picture(&settings, none), None);

    settings.path = Some("/walls/one.png".into());
    assert_eq!(first_picture(&settings, none), settings.path);
    settings.mode = Mode::Solid;
    assert_eq!(first_picture(&settings, none), None);

    let folder = std::env::temp_dir();
    let slide = folder.join("slide.png");
    settings.mode = Mode::Fill;
    settings.path = Some(folder);
    assert_eq!(first_picture(&settings, none), None);
    assert_eq!(
        first_picture(&settings, || Some("/elsewhere/slide.png".into())),
        None
    );
    assert_eq!(
        first_picture(&settings, || Some(slide.clone())),
        Some(slide)
    );
}

#[cfg(test)]
mod jpeg;
