//! Wallpaper client: draws images on every output through wlr-layer-shell.
//!
//! One thread owns the Wayland connection. A second thread decodes and scales
//! images and wakes the first through a socket pair.

#![forbid(unsafe_code)]

mod damage;
mod options;
mod paint;
mod playlist;
mod protocol;
mod screen;

use options::{Options, Settings};
use playlist::Playlist;
use screen::Screen;
use std::{
    collections::BTreeMap,
    error::Error,
    io::{Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread::JoinHandle,
};

use stilra_wlclient::{
    Deadline, OutputId, Outputs, Poll, Scaling, Source,
    layer::ZwlrLayerShellV1,
    monotonic_ns,
    wayland_client::{
        QueueHandle,
        protocol::{wl_compositor::WlCompositor, wl_shm::WlShm},
    },
};

use stilra_sys::event::Signals;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Poll token: Wayland events are readable.
const TOKEN_WAYLAND: u64 = 1;

/// Poll token: SIGINT or SIGTERM arrived.
const TOKEN_TERMINATION: u64 = 2;

/// Poll token: the rotation or prefetch timer fired.
const TOKEN_TIMER: u64 = 3;

/// Poll token: the image worker finished a job.
const TOKEN_WORKER: u64 = 4;

/// Smallest prefetch lead, in nanoseconds, however fast the worker was.
const MIN_PREFETCH_LEAD_NS: u64 = 1_000_000_000;

/// Prefetch lead as a multiple of the last preparation time.
const PREFETCH_LEAD_FACTOR: u64 = 2;

/// Highest wl_compositor version used.
const MAX_COMPOSITOR_VERSION: u32 = 4;

/// wl_shm version used; later versions add nothing needed here.
const SHM_VERSION: u32 = 1;

/// Highest layer shell version used.
const MAX_LAYER_SHELL_VERSION: u32 = 4;

/// Request for the image worker to prepare one screen's next image.
struct Job {
    id: u32,
    generation: u64,
    size: (usize, usize),
    settings: Settings,
    playlist: Option<Playlist>,
    resume: Option<PathBuf>,
}

/// The worker's answer to a `Job`.
struct Ready {
    preparation_ns: u64,
    id: u32,
    generation: u64,
    playlist: Playlist,
    pixels: std::result::Result<Vec<u32>, String>,
}

struct State {
    options: Options,
    /// Request frame callbacks for flow measurements.
    measure: bool,
    compositor: WlCompositor,
    shell: ZwlrLayerShellV1,
    shm: WlShm,
    outputs: Outputs,
    scaling: Scaling,
    screens: BTreeMap<OutputId, Screen>,
    jobs: Sender<Job>,
}

/// Whether the screen needs its next image prepared now.
fn needs_job(screen: &Screen, now: u64, prefetch_at: u64, interval: u64) -> bool {
    if screen.working || screen.next.is_some() {
        return false;
    }

    let rotates = interval > 0 && screen.playlist.as_ref().is_some_and(Playlist::multiple);
    let prefetch_due = screen.started.is_none() && now >= prefetch_at && rotates;

    screen.current.is_none() || prefetch_due
}

/// When the screen next needs attention, if a timer is required.
fn wake_time(screen: &Screen, now: u64, prefetch_at: u64, interval: u64) -> Option<u64> {
    let wake = if screen.next.is_none() && !screen.working {
        prefetch_at
    } else {
        screen.deadline
    };
    let rotates = screen.working || screen.playlist.as_ref().is_some_and(Playlist::multiple);
    let idle = screen.current.is_some() && screen.started.is_none();

    (idle && wake > now && interval > 0 && rotates).then_some(wake)
}

impl State {
    /// Advance every screen: create surfaces, paint, start jobs.
    ///
    /// Returns the earliest time a timer must wake the loop.
    fn update(&mut self, queue: &QueueHandle<Self>, now: u64) -> Result<Option<u64>> {
        let mut earliest: Option<u64> = None;

        for (&id, screen) in &mut self.screens {
            let Some(output) = self.outputs.get(id) else {
                continue;
            };

            if screen.layer.is_none() {
                screen.create(
                    id,
                    output.wl_output(),
                    (&self.compositor, &self.shell, &self.scaling),
                    queue,
                );
            }

            let Some(size) = screen.size() else {
                continue;
            };

            if screen.settings.is_none() {
                screen.settings = Some(self.options.settings(output.name()));
            }

            let paint_due = screen.current.is_none() || now >= screen.deadline;

            if screen.next.is_some() && paint_due && screen.clock.ready() {
                screen.paint(&self.shm, queue, now, self.measure)?;
            }

            let settings = screen.settings.as_ref().unwrap();
            let interval = settings.interval;
            let prefetch_at = screen.deadline.saturating_sub(screen.prefetch_lead);

            if needs_job(screen, now, prefetch_at, interval) {
                let resume = screen
                    .current
                    .is_none()
                    .then(|| screen.shown.clone())
                    .flatten();

                self.jobs.send(Job {
                    id,
                    generation: screen.generation,
                    size,
                    settings: settings.clone(),
                    resume,
                    playlist: screen.playlist.take(),
                })?;
                screen.working = true;
            }

            if let Some(wake) = wake_time(screen, now, prefetch_at, interval) {
                earliest = Some(earliest.map_or(wake, |current| current.min(wake)));
            }
        }

        Ok(earliest)
    }

    /// Store a finished job's pixels unless the screen was reset meanwhile.
    fn accept_ready(&mut self, ready: Ready) -> Result<()> {
        let Some(screen) = self.screens.get_mut(&ready.id) else {
            return Ok(());
        };

        if screen.generation != ready.generation {
            return Ok(());
        }

        let lead = ready.preparation_ns.saturating_mul(PREFETCH_LEAD_FACTOR);
        screen.prefetch_lead = lead.max(MIN_PREFETCH_LEAD_NS);
        screen.working = false;
        screen.playlist = Some(ready.playlist);
        screen.next = Some(ready.pixels?);

        Ok(())
    }
}

/// Run image jobs until either channel closes, waking the main loop after each.
fn spawn_image_worker(
    jobs: Receiver<Job>,
    results: Sender<Ready>,
    mut wake: UnixStream,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("wallpaper-image".into())
        .spawn(move || {
            for job in jobs {
                let started = monotonic_ns();
                let mut playlist = job.playlist.unwrap_or_else(|| Playlist::new(&job.settings));
                let (width, height) = job.size;
                let pixels = playlist.next(&job.settings, width, height, job.resume);
                let ready = Ready {
                    preparation_ns: monotonic_ns() - started,
                    id: job.id,
                    generation: job.generation,
                    playlist,
                    pixels,
                };

                if results.send(ready).is_err() || wake.write_all(&[1]).is_err() {
                    break;
                }
            }
        })
}

fn run(options: Options) -> Result<()> {
    let signals = Signals::new()?;
    let (mut source, globals) = Source::<State>::connect()?;
    let queue = source.handle();
    let (jobs, job_receiver) = mpsc::channel();
    let (result_sender, ready) = mpsc::channel();
    let (mut wake_reader, wake_writer) = UnixStream::pair()?;
    spawn_image_worker(job_receiver, result_sender, wake_writer)?;

    let mut state = State {
        options,
        measure: std::env::var_os("WM_WALLPAPER_MEASURE").is_some(),
        compositor: globals.bind(&queue, MAX_COMPOSITOR_VERSION)?,
        shell: globals.bind(&queue, MAX_LAYER_SHELL_VERSION)?,
        shm: globals.bind(&queue, SHM_VERSION)?,
        outputs: Outputs::new(&globals, &queue),
        scaling: Scaling::bind(&globals, &queue),
        screens: BTreeMap::new(),
        jobs,
    };

    let mut deadline = Deadline::new()?;
    let poll = Poll::new()?;
    source.watch(&poll, TOKEN_WAYLAND)?;
    poll.watch(signals.termination.as_fd(), TOKEN_TERMINATION)?;
    deadline.watch(&poll, TOKEN_TIMER)?;
    poll.watch(wake_reader.as_fd(), TOKEN_WORKER)?;

    loop {
        source.dispatch(&mut state)?;

        let wake = state.update(&queue, monotonic_ns())?;
        deadline.set(wake)?;

        // A failed flush means the compositor is gone: exit quietly.
        let Ok(armed) = source.prepare(&poll) else {
            break;
        };

        if !armed {
            continue;
        }

        let token = poll.wait()?;

        match source.ready(token) {
            Ok(true) => continue,
            Ok(false) => (),
            Err(_) => break,
        }

        match token {
            TOKEN_TERMINATION => break,
            TOKEN_TIMER => deadline.fire()?,
            TOKEN_WORKER => {
                wake_reader.read_exact(&mut [0])?;
                state.accept_ready(ready.recv()?)?;
            }
            _ => unreachable!(),
        }
    }

    Ok(())
}

fn main() {
    let options = Options::parse().unwrap_or_else(|error| {
        eprintln!("wallpaper: {error}\n{}", options::USAGE);
        std::process::exit(2)
    });

    if let Err(error) = run(options) {
        eprintln!("wallpaper: {error}");
        std::process::exit(1);
    }
}
