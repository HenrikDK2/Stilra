//! Wallpaper client: draws images on every output through wlr-layer-shell.
//!
//! One thread owns the Wayland connection. A second thread decodes and scales
//! images and wakes the first through a socket pair.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap"
    )
)]

mod options;
mod prepare;
mod protocol;
mod screen;

use options::Options;
use prepare::{Finished, Job, Ready, Reply, Stash, Work, preview_can_wait};
use screen::Screen;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::Sender,
};
use stilra_image::published;

use stilra_app::LayerViews;
use stilra_wlclient::{
    LayerSurface, OutputId,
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

struct State {
    compositor: Option<u32>,
    options: Options,
    solids: Option<WpSinglePixelBufferManagerV1>,
    /// Request frame callbacks for flow measurements.
    measure: bool,
    screens: LayerViews<Screen>,
    jobs: Sender<Work>,
    /// The worker may keep a decoded file for an output that still waits for its picture.
    decoded_kept: bool,
    /// Outputs whose shown slide is currently stashed off-heap in the image worker.
    stashed: BTreeSet<OutputId>,
}

/// Both globals are required to stretch a single-pixel fill.
fn can_present_solid(manager: bool, viewport: bool) -> bool {
    manager && viewport
}

/// Name the pictures of output `id` are remembered and published under. A second monitor
/// with the same description gets its connector added.
fn picture_name(
    id: OutputId,
    output: &stilra_wlclient::Output,
    names: &mut BTreeMap<OutputId, String>,
) -> String {
    let name = |twin| published::name(output.name(), output.description(), twin);
    let plain = name(false);
    let twin = names
        .iter()
        .any(|(&other, used)| other != id && *used == plain);
    let chosen = if twin { name(true) } else { plain };
    names.insert(id, chosen.clone());

    chosen
}

impl State {
    /// Picture names of the outputs that have one.
    fn names_in_use(&self) -> BTreeMap<OutputId, String> {
        self.screens
            .iter()
            .filter(|(_, screen)| !screen.output.is_empty())
            .map(|(id, screen)| (id, screen.output.clone()))
            .collect()
    }

    /// Advance every screen: create surfaces, paint, start jobs.
    ///
    /// Returns the earliest time a timer must wake the loop.
    fn update(&mut self, queue: &QueueHandle<Self>, now: u64) -> Result<Option<u64>> {
        let mut earliest: Option<u64> = None;
        let mut waiting = self.screens.iter().filter(|(_, s)| s.needs_first()).count();
        let mut names = self.names_in_use();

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
                    screen.settings =
                        Some(self.options.settings(output.name(), output.description()));
                    screen.output = picture_name(id, output, &mut names);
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
                    let shown =
                        screen.paint(&mut view, queue, now, self.measure, self.solids.as_ref())?;

                    if let Some(shown) = shown {
                        if shown.stash {
                            self.stashed.insert(id);
                        }

                        self.jobs
                            .send(Work::Finish(Finished {
                                compositor: self.compositor,
                                id,
                                generation: screen.generation,
                                shown,
                            }))
                            .map_err(std::io::Error::other)?;
                    }
                }

                let settings = screen.settings.as_ref().expect("set above");
                let interval = settings.interval;
                let prefetch_at = screen.deadline.saturating_sub(screen.prefetch_lead);

                if !solid_ready && screen.needs_job(now, prefetch_at, interval) {
                    let resume = screen
                        .current
                        .is_none()
                        .then(|| screen.shown.clone())
                        .flatten();
                    waiting = waiting.saturating_sub(usize::from(screen.needs_first()));
                    let shared = screen.current.is_none() && waiting > 0;
                    self.decoded_kept |= shared;
                    let reload = std::mem::take(&mut screen.reload);

                    if reload {
                        self.stashed.remove(&id);
                    }

                    self.jobs
                        .send(Work::Image(Job {
                            compositor: self.compositor,
                            preview_later: screen.current.is_none() && preview_can_wait(interval),
                            shared,
                            id,
                            generation: screen.generation,
                            size,
                            settings: settings.clone(),
                            resume,
                            reload,
                            playlist: screen.playlist.take(),
                        }))
                        .map_err(std::io::Error::other)?;
                    screen.working = true;
                }

                if let Some(wake) = screen.wake_time(now, prefetch_at, interval) {
                    earliest = Some(earliest.map_or(wake, |current| current.min(wake)));
                }

                Ok(())
            },
        )?;

        self.prune_worker_state()?;

        Ok(earliest)
    }

    /// Drop stashed slides for reset/removed outputs and free shared initial decodes once shown.
    fn prune_worker_state(&mut self) -> Result<()> {
        if !self.stashed.is_empty() {
            let stale: Vec<_> = self
                .stashed
                .iter()
                .copied()
                .filter(|&id| !self.screens.get_mut(id).is_some_and(|screen| screen.reload))
                .collect();

            for id in stale {
                self.stashed.remove(&id);
                self.jobs
                    .send(Work::Discard(id))
                    .map_err(std::io::Error::other)?;
            }
        }

        // An output with a plain colour, or one that went away, asks for no picture, so
        // only this frees the file that was decoded for it.
        let mut shown = self
            .screens
            .iter()
            .map(|(_, screen)| screen.current.is_some());

        if self.decoded_kept
            && shown
                .next()
                .is_some_and(|first| first && shown.all(|one| one))
        {
            self.decoded_kept = false;
            self.jobs
                .send(Work::Forget)
                .map_err(std::io::Error::other)?;
        }

        Ok(())
    }

    fn accept(&mut self, reply: Reply) -> Result<()> {
        match reply {
            Reply::Image(ready) => self.accept_ready(ready),
            Reply::Preview {
                id,
                generation,
                preview,
            } => {
                if let Some(screen) = self.screens.get_mut(id)
                    && screen.generation == generation
                {
                    screen.present_preview(preview);
                }

                Ok(())
            }
            Reply::Done => Ok(()),
        }
    }

    /// Store a finished job's pixels unless the screen was reset meanwhile.
    fn accept_ready(&mut self, ready: Ready) -> Result<()> {
        let Some(screen) = self.screens.get_mut(ready.id) else {
            return Ok(());
        };

        if screen.generation != ready.generation {
            return Ok(());
        }

        let pixels = ready.pixels.map_err(std::io::Error::other)?;
        let lead = ready.preparation_ns.saturating_mul(PREFETCH_LEAD_FACTOR);
        screen.prefetch_lead = lead.max(MIN_PREFETCH_LEAD_NS);
        screen.working = false;
        screen.playlist = Some(ready.playlist);

        if let Some(previous) = ready.previous_pixels {
            screen.current = Some(previous);
        }

        screen.next_preview = ready.preview;
        screen.preview_later = ready.preview_later;
        screen.next = Some(pixels);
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

fn run(options: Options) -> Result<()> {
    let signals = Signals::new()?;
    let mut pictures = prepare::ahead(&options.settings("", ""));
    let mut stash = Stash::new();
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
        move |work| prepare::perform(&mut pictures, &mut stash, work),
        State::accept,
    )?;

    let mut state = State {
        compositor: globals.compositor_pid(),
        options,
        measure: stilra_sys::test_var!("WM_WALLPAPER_MEASURE").is_some(),
        solids: globals.try_bind(&queue, 1),
        screens: LayerViews::bind(&globals, &queue)?,
        jobs,
        decoded_kept: true,
        stashed: BTreeSet::new(),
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
