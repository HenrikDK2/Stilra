#![forbid(unsafe_code)]
mod buffer;
mod options;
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
    sync::mpsc::{self, Receiver, Sender},
};

use wayland_client::{
    Connection, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_shm::WlShm},
};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;
use wm_sys::{
    event::{Poll, Signals, Timer},
    time::monotonic_ns,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
struct Job {
    id: u32,
    generation: u64,
    size: (usize, usize),
    settings: Settings,
    playlist: Option<Playlist>,
    resume: Option<std::path::PathBuf>,
}

struct Ready {
    preparation_ns: u64,
    id: u32,
    generation: u64,
    playlist: Playlist,
    pixels: std::result::Result<Vec<u32>, String>,
}

struct State {
    options: Options,
    compositor: Option<WlCompositor>,
    shell: Option<ZwlrLayerShellV1>,
    shm: Option<WlShm>,
    screens: BTreeMap<u32, Screen>,
    jobs: Sender<Job>,
}

impl State {
    fn update(&mut self, q: &QueueHandle<Self>, now: u64) -> Result<Option<u64>> {
        let mut next = None;
        for (&id, s) in &mut self.screens {
            if s.surface.is_none()
                && let (Some(comp), Some(shell)) = (&self.compositor, &self.shell)
            {
                s.create(id, comp, shell, q);
            }
            let Some(size) = s.size() else {
                continue;
            };
            if s.settings.is_none() {
                s.settings = Some(self.options.settings(&s.name));
            }
            if s.next.is_some()
                && (s.current.is_none() || now >= s.deadline)
                && s.frame_ready
                && let Some(shm) = &self.shm
            {
                s.paint(id, shm, q, now)?;
            }
            let settings = s.settings.as_ref().unwrap();
            let prefetch = s.deadline.saturating_sub(s.prefetch_lead);
            if !s.working
                && s.next.is_none()
                && (s.current.is_none()
                    || (s.started.is_none()
                        && now >= prefetch
                        && settings.interval > 0
                        && s.playlist.as_ref().is_some_and(Playlist::multiple)))
            {
                self.jobs.send(Job {
                    id,
                    generation: s.generation,
                    size,
                    settings: settings.clone(),
                    resume: if s.current.is_none() {
                        s.shown.clone()
                    } else {
                        None
                    },
                    playlist: s.playlist.take(),
                })?;
                s.working = true;
            }
            let wake = if s.next.is_none() && !s.working {
                prefetch
            } else {
                s.deadline
            };
            if s.current.is_some()
                && s.started.is_none()
                && wake > now
                && settings.interval > 0
                && (s.working || s.playlist.as_ref().is_some_and(Playlist::multiple))
            {
                next = Some(next.map_or(wake, |n: u64| n.min(wake)));
            }
        }
        Ok(next)
    }
}

fn run(options: Options) -> Result<()> {
    let signals = Signals::new()?;
    let conn = Connection::connect_to_env()?;
    let mut queue = conn.new_event_queue();
    let q = queue.handle();
    let _registry = conn.display().get_registry(&q, ());
    let (jobs, rx): (Sender<Job>, Receiver<Job>) = mpsc::channel();
    let (tx, ready) = mpsc::channel();
    let (mut recv, mut wake) = UnixStream::pair()?;
    std::thread::Builder::new()
        .name("wallpaper-image".into())
        .spawn(move || {
            for j in rx {
                let start = monotonic_ns();
                let mut playlist = j.playlist.unwrap_or_else(|| Playlist::new(&j.settings));
                let pixels = playlist.next(&j.settings, j.size.0, j.size.1, j.resume);
                if tx
                    .send(Ready {
                        preparation_ns: monotonic_ns() - start,
                        id: j.id,
                        generation: j.generation,
                        playlist,
                        pixels,
                    })
                    .is_err()
                    || wake.write_all(&[1]).is_err()
                {
                    break;
                }
            }
        })?;
    let mut state = State {
        options,
        compositor: None,
        shell: None,
        shm: None,
        screens: BTreeMap::new(),
        jobs,
    };
    queue.roundtrip(&mut state)?;
    if state.compositor.is_none() || state.shell.is_none() || state.shm.is_none() {
        return Err("compositor lacks layer-shell, wl_compositor or wl_shm".into());
    }
    let mut timer = Timer::new()?;
    let poll = Poll::new()?;
    poll.watch(conn.as_fd(), 1)?;
    poll.watch(signals.termination.as_fd(), 2)?;
    poll.watch(timer.as_fd(), 3)?;
    poll.watch(recv.as_fd(), 4)?;
    let mut armed = None;
    loop {
        queue.dispatch_pending(&mut state)?;
        let deadline = state.update(&q, monotonic_ns())?;
        if deadline != armed {
            timer.set(deadline.map_or(0, |t| t.saturating_sub(monotonic_ns()).max(1)))?;
            armed = deadline;
        }
        if conn.flush().is_err() {
            break;
        }
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let token = poll.wait()?;
        if token == 1 {
            if let Err(e) = guard.read() {
                match e {
                    wayland_client::backend::WaylandError::Io(err)
                        if err.kind() == std::io::ErrorKind::WouldBlock => {}
                    _ => break,
                }
            }
            continue;
        }
        drop(guard);
        match token {
            2 => break,
            3 => {
                timer.consume()?;
                armed = None;
            }
            4 => {
                recv.read_exact(&mut [0])?;
                let r = ready.recv()?;
                if let Some(s) = state.screens.get_mut(&r.id)
                    && s.generation == r.generation
                {
                    s.prefetch_lead = r.preparation_ns.saturating_mul(2).max(1_000_000_000);
                    s.working = false;
                    s.playlist = Some(r.playlist);
                    s.next = Some(r.pixels?);
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

fn main() {
    let options = Options::parse().unwrap_or_else(|e| {
        eprintln!("wallpaper: {e}\n{}", options::USAGE);
        std::process::exit(2)
    });
    if let Err(e) = run(options) {
        eprintln!("wallpaper: {e}");
        std::process::exit(1);
    }
}
