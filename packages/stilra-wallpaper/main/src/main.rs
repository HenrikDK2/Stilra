//! Wallpaper client: draws images on every output through wlr-layer-shell.
//!
//! One thread owns the Wayland connection. A second thread decodes and scales
//! images and wakes the first through a socket pair.

#![forbid(unsafe_code)]

mod options;
mod protocol;
mod screen;

use options::{Options, Settings};
use screen::Screen;
use std::{path::PathBuf, sync::mpsc::Sender};
use stilra_image::{Image, Playlist, wallpaper::Preview};

use stilra_app::LayerViews;
use stilra_wlclient::{
    LayerSurface,
    layer::{Anchor, Layer},
    monotonic_ns,
    wayland_client::QueueHandle,
    wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
};

use stilra_sys::event::Signals;

type Result<T> = std::io::Result<T>;

/// Smallest prefetch lead, in nanoseconds, however fast the worker was.
const MIN_PREFETCH_LEAD_NS: u64 = 1_000_000_000;

/// Prefetch lead as a multiple of the last preparation time.
const PREFETCH_LEAD_FACTOR: u64 = 2;

/// Request for the image worker to prepare one screen's next image.
struct Job {
    compositor: Option<u32>,
    id: u32,
    generation: u64,
    size: (usize, usize),
    settings: Settings,
    playlist: Option<Playlist>,
    /// Decode the file on screen again as the transition's old image.
    reload: bool,
    resume: Option<PathBuf>,
}

/// The worker's answer to a `Job`.
struct Ready {
    preparation_ns: u64,
    id: u32,
    generation: u64,
    playlist: Playlist,
    previous_pixels: Option<Vec<u32>>,
    preview: Option<Preview>,
    pixels: std::result::Result<Vec<u32>, String>,
}

struct State {
    compositor: Option<u32>,
    options: Options,
    solids: Option<WpSinglePixelBufferManagerV1>,
    /// Request frame callbacks for flow measurements.
    measure: bool,
    screens: LayerViews<Screen>,
    jobs: Sender<Job>,
}

/// Both globals are required to stretch a single-pixel fill.
fn can_present_solid(manager: bool, viewport: bool) -> bool {
    manager && viewport
}

/// Whether the screen needs its next image prepared now.
fn needs_job(screen: &Screen, now: u64, prefetch_at: u64, interval: u64) -> bool {
    if screen.working || screen.next.is_some() {
        return false;
    }

    let rotates = interval > 0 && screen.playlist.as_ref().is_some_and(Playlist::multiple);
    let prefetch_due = !screen.transition.running() && now >= prefetch_at && rotates;

    screen.current.is_none() || prefetch_due
}

/// When the screen next needs attention, if a timer is required.
fn wake_time(screen: &Screen, now: u64, prefetch_at: u64, interval: u64) -> Option<u64> {
    let wake = if screen.next.is_none() && !screen.working {
        prefetch_at
    } else {
        screen.deadline
    };
    let active = screen.next.is_some()
        || screen.working
        || screen.playlist.as_ref().is_some_and(Playlist::multiple);
    let idle = screen.current.is_some() && !screen.transition.running();

    (idle && wake > now && interval > 0 && active).then_some(wake)
}

impl State {
    /// Advance every screen: create surfaces, paint, start jobs.
    ///
    /// Returns the earliest time a timer must wake the loop.
    fn update(&mut self, queue: &QueueHandle<Self>, now: u64) -> Result<Option<u64>> {
        let mut earliest: Option<u64> = None;

        self.screens.update(
            queue,
            |_| {
                LayerSurface::builder(Layer::Background)
                    .namespace("wallpaper")
                    .anchor(Anchor::all())
                    .exclusive_zone(-1)
                    .input_passthrough()
            },
            |output, screen, mut view| -> Result<()> {
                let id = output.id();
                let physical = view.size();
                let size = (physical.width as usize, physical.height as usize);

                if screen.settings.is_none() {
                    screen.settings = Some(self.options.settings(output.name()));
                    screen.output = output.name().to_owned();
                    // A new session starts on the picture the last one showed.
                    screen.shown = screen
                        .shown
                        .take()
                        .or_else(|| stilra_image::shown::get(&screen.output));
                }

                let paint_due = screen.current.is_none() || now >= screen.deadline;
                let solid_ready = can_present_solid(self.solids.is_some(), view.has_viewport())
                    && screen.settings.as_ref().is_some_and(|settings| {
                        settings.path.is_none() || settings.mode == stilra_image::Mode::Solid
                    });

                if (screen.next.is_some() && paint_due) || (solid_ready && screen.current.is_none())
                {
                    screen.paint(&mut view, queue, now, self.measure, self.solids.as_ref())?;
                }

                let settings = screen.settings.as_ref().unwrap();
                let interval = settings.interval;
                let prefetch_at = screen.deadline.saturating_sub(screen.prefetch_lead);

                if !solid_ready && needs_job(screen, now, prefetch_at, interval) {
                    let resume = screen
                        .current
                        .is_none()
                        .then(|| screen.shown.clone())
                        .flatten();

                    self.jobs
                        .send(Job {
                            compositor: self.compositor,
                            id,
                            generation: screen.generation,
                            size,
                            settings: settings.clone(),
                            resume,
                            playlist: screen.playlist.take(),
                            reload: std::mem::take(&mut screen.reload),
                        })
                        .map_err(std::io::Error::other)?;
                    screen.working = true;
                }

                if let Some(wake) = wake_time(screen, now, prefetch_at, interval) {
                    earliest = Some(earliest.map_or(wake, |current| current.min(wake)));
                }

                Ok(())
            },
        )?;

        Ok(earliest)
    }

    /// Store a finished job's pixels unless the screen was reset meanwhile.
    fn accept_ready(&mut self, ready: Ready) -> Result<()> {
        let Some(screen) = self.screens.get_mut(ready.id) else {
            return Ok(());
        };

        if screen.generation != ready.generation {
            return Ok(());
        }

        let lead = ready.preparation_ns.saturating_mul(PREFETCH_LEAD_FACTOR);
        screen.prefetch_lead = lead.max(MIN_PREFETCH_LEAD_NS);
        screen.working = false;
        screen.playlist = Some(ready.playlist);

        if let Some(previous) = ready.previous_pixels {
            screen.current = Some(previous);
        }

        screen.next_preview = ready.preview;
        screen.next = Some(ready.pixels.map_err(std::io::Error::other)?);
        stilra_app::profiling::wire_milestone("wallpaper-preload", || {
            [
                u64::from(ready.id),
                ready.generation,
                screen
                    .current
                    .as_ref()
                    .map_or(0, |p| p.capacity() as u64 * 4),
                screen.next.as_ref().map_or(0, |p| p.capacity() as u64 * 4),
            ]
        });

        Ok(())
    }
}

/// Run image jobs until either channel closes, waking the main loop after each.
fn prepare_image(job: Job) -> Ready {
    let started = monotonic_ns();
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
            stilra_app::profiling::stage(
                "service:wallpaper-reload",
                [job.generation, u64::from(job.id), 0],
                || playlist.reload_last(width, height),
            )
        })
        .flatten();
    let pixels = stilra_app::profiling::stage(
        "service:wallpaper-prepare",
        [job.generation, u64::from(job.id), 0],
        || {
            playlist.next(width, height, job.resume, |path, error| {
                stilra_log::warn!("app", "wallpaper: {}: {error}", path.display());
            })
        },
    );

    let mut preview = None;
    let pixels = pixels.map(|pixels| {
        let image = Image {
            width,
            height,
            pixels,
        };
        preview = job
            .compositor
            .and_then(|pid| Preview::prepare(pid, job.id, &image));
        image.pixels
    });

    Ready {
        preview,
        preparation_ns: monotonic_ns() - started,
        id: job.id,
        generation: job.generation,
        playlist,
        previous_pixels,
        pixels,
    }
}

fn run(options: Options) -> Result<()> {
    let signals = Signals::new()?;
    let (mut runtime, globals) = stilra_app::Runtime::<State>::connect_profiled(|state| {
        for (output, screen) in state.screens.iter() {
            let bytes = screen
                .current
                .iter()
                .chain(&screen.next)
                .map(|pixels| pixels.capacity() * size_of::<u32>())
                .sum();
            stilra_app::profiling::memory("memory:Wallpaper decoded images", bytes, output, (0, 0));
        }
    })?;
    let queue = runtime.queue();
    runtime.on_readable(&signals.termination, |_, _| Ok(false))?;
    let jobs = stilra_app::worker(
        &mut runtime,
        "wallpaper-image",
        prepare_image,
        State::accept_ready,
    )?;

    let mut state = State {
        compositor: globals.compositor_pid(),
        options,
        measure: stilra_sys::test_var!("WM_WALLPAPER_MEASURE").is_some(),
        solids: globals.try_bind(&queue, 1),
        screens: LayerViews::bind(&globals, &queue)?,
        jobs,
    };

    runtime.run(&mut state, |state| state.update(&queue, monotonic_ns()))
}

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: stilra_sys_profiling::heap_profile::SamplingAllocator =
    stilra_sys_profiling::heap_profile::SamplingAllocator;

fn main() {
    // PERF: cap glibc malloc arenas before decode/publish worker threads allocate.
    stilra_sys::memory::tune_heap(2);
    let _logs = stilra_log::init("wallpaper");

    let options = stilra_app::usage_or_exit("wallpaper", options::USAGE, Options::parse());

    stilra_app::command("wallpaper", || {
        stilra_app::profiling::on_exit("wallpaper", || run(options))
    });
}

#[test]
fn single_pixel_needs_both_protocols_to_skip_shared_memory() {
    assert!(!can_present_solid(true, false));
    assert!(!can_present_solid(false, true));
    assert!(!can_present_solid(false, false));
    assert!(can_present_solid(true, true));
}
