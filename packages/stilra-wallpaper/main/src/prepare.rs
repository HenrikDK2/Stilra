//! The image worker: decodes and scales each picture, then blurs it for the lock screen.

use crate::{options::Settings, screen::publish};
use std::path::PathBuf;
use stilra_app::profiling;
use stilra_image::{Image, Mode, Pictures, Playlist, shown, wallpaper::Preview};
use stilra_wlclient::monotonic_ns;

/// One serial queue, so a picture's preview is always answered before the next picture.
pub enum Work {
    Image(Job),
    Finish(Finished),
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
    Forgotten,
}

/// Request for the image worker to prepare one screen's next image.
pub struct Job {
    pub compositor: Option<u32>,
    pub id: u32,
    pub generation: u64,
    pub size: (usize, usize),
    pub settings: Settings,
    pub playlist: Option<Playlist>,
    /// Decode the file on screen again as the transition's old image.
    pub reload: bool,
    pub resume: Option<PathBuf>,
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
    pub previous_pixels: Option<Vec<u32>>,
    pub preview: Option<Preview>,
    pub preview_later: bool,
    pub pixels: std::result::Result<Vec<u32>, String>,
}

/// A picture that is on screen and that nothing else draws from.
pub struct Shown {
    pub path: Option<PathBuf>,
    pub size: (usize, usize),
    pub pixels: Vec<u32>,
}

/// The first picture is on screen: blur its preview, then remember and publish it.
pub struct Finished {
    pub compositor: Option<u32>,
    pub id: u32,
    pub generation: u64,
    pub output: String,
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

pub fn perform(pictures: &mut Pictures, work: Work) -> Reply {
    match work {
        Work::Image(job) => Reply::Image(prepare_image(pictures, job)),
        Work::Finish(finished) => {
            // Every output known at login has its picture by now.
            pictures.forget();
            finish(finished)
        }
        Work::Forget => {
            pictures.forget();
            Reply::Forgotten
        }
    }
}

fn finish(finished: Finished) -> Reply {
    let Finished {
        compositor,
        id,
        generation,
        output,
        shown,
    } = finished;
    let (width, height) = shown.size;
    let image = Image {
        width,
        height,
        pixels: shown.pixels,
    };
    let preview = compositor.and_then(|pid| Preview::prepare(pid, id, &image));
    profiling::phase("wallpaper:preview");
    publish(&output, shown.path, shown.size, image.pixels);

    Reply::Preview {
        id,
        generation,
        preview,
    }
}

fn prepare_image(pictures: &mut Pictures, job: Job) -> Ready {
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
                || playlist.reload_last(width, height),
            )
        })
        .flatten();
    let pixels = profiling::stage(
        "service:wallpaper-prepare",
        [job.generation, u64::from(job.id), 0],
        || {
            playlist.next(job.size, job.resume, pictures, job.shared, |path, error| {
                stilra_log::warn!("app", "wallpaper: {}: {error}", path.display());
            })
        },
    );
    profiling::phase("wallpaper:placed");

    let mut preview = None;
    let pixels = pixels.map(|pixels| {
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
fn the_first_picture_is_answered_before_its_preview_is_blurred() {
    let mut pictures = Pictures::default();
    let job = |preview_later| {
        Work::Image(Job {
            compositor: Some(std::process::id()),
            id: 7,
            generation: 3,
            size: (64, 32),
            settings: Settings::defaults(),
            playlist: None,
            reload: false,
            resume: None,
            preview_later,
            shared: false,
        })
    };
    let Reply::Image(first) = perform(&mut pictures, job(true)) else {
        panic!("a picture job answers with a picture");
    };
    assert!(first.preview.is_none() && first.preview_later);
    let pixels = first.pixels.unwrap();

    let Reply::Preview { id, generation, .. } = perform(
        &mut pictures,
        Work::Finish(Finished {
            compositor: Some(std::process::id()),
            id: 7,
            generation: 3,
            output: String::new(),
            shown: Shown {
                path: None,
                size: (64, 32),
                pixels,
            },
        }),
    ) else {
        panic!("a shown picture answers with its preview");
    };
    assert_eq!((id, generation), (7, 3));

    let Reply::Image(later) = perform(&mut pictures, job(false)) else {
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
