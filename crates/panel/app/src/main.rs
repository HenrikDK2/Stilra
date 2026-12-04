#![forbid(unsafe_code)]
mod buffer;
mod clock;
mod config;
mod damage;
mod dock;
mod input;
mod paint;
mod protocol;
mod providers;
mod screen;
mod shadow;
mod text;
mod theme;
mod widgets;

use clock::{ClockReading, ClockSource, system_clock};
use screen::Screen;
use std::time::SystemTime;
use std::{collections::BTreeMap, error::Error, os::fd::AsFd};
use text::Text;
use wayland_client::{
    Connection,
    protocol::{
        wl_compositor::WlCompositor, wl_keyboard::WlKeyboard, wl_pointer::WlPointer,
        wl_seat::WlSeat, wl_shm::WlShm,
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;
use wm_sys::{
    event::{Poll, Signals, Timer},
    inotify::Watch,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
#[derive(Default)]
struct State {
    compositor: Option<WlCompositor>,
    shell: Option<ZwlrLayerShellV1>,
    shm: Option<WlShm>,
    screens: BTreeMap<u32, Screen>,
    seat: Option<WlSeat>,
    seat_name: Option<u32>,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    pointer_output: Option<u32>,
    keyboard_output: Option<u32>,
}

struct Content {
    config: config::Config,
    clock: ClockReading,
    text: Text,
    measure: bool,
}

const WAYLAND: u64 = 1;
const TERMINATE: u64 = 2;
const CONFIG: u64 = 3;
const MINUTE: u64 = 4;

fn run() -> Result<()> {
    let path = config::path()?;
    let mut watch = path.as_deref().map(Watch::new).transpose()?;
    let config = config::load(path.as_deref());
    let mut timer = Timer::new()?;
    let clock_source = system_clock();
    let mut content = Content {
        text: Text::new(&config),
        config,
        clock: clock_source.read(SystemTime::now()),
        measure: std::env::var_os("WM_PANEL_MEASURE").is_some(),
    };

    timer.set(content.clock.next_tick.as_nanos() as u64)?;
    let signals = Signals::new()?;
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    let _registry = connection.display().get_registry(&handle, ());
    let mut state = State::default();
    queue.roundtrip(&mut state)?;
    let compositor = state.compositor.clone().ok_or("missing wl_compositor")?;
    let shell = state.shell.clone().ok_or("missing layer shell")?;
    let shm = state.shm.clone().ok_or("missing wl_shm")?;
    let poll = Poll::new()?;
    poll.watch(timer.as_fd(), MINUTE)?;
    poll.watch(connection.as_fd(), WAYLAND)?;
    poll.watch(signals.termination.as_fd(), TERMINATE)?;

    if let Some(w) = &watch {
        poll.watch(w.as_fd(), CONFIG)?
    }

    loop {
        queue.dispatch_pending(&mut state)?;

        for (&id, screen) in &mut state.screens {
            if screen.surface.is_none() {
                screen.create(id, &compositor, &shell, &handle)
            }

            screen.paint(id, &shm, &handle, &mut content)?;
        }

        connection.flush()?;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };

        match poll.wait()? {
            WAYLAND => match guard.read() {
                Ok(_) => (),
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            },
            TERMINATE => break,
            CONFIG => {
                drop(guard);

                if watch.as_mut().unwrap().changed()? {
                    let next = config::load(path.as_deref());

                    if next != content.config {
                        if next.font != content.config.font || next.mono != content.config.mono {
                            content.text = Text::new(&next);
                        }

                        for screen in state.screens.values_mut() {
                            screen.reload(&next, &content.config)
                        }

                        content.config = next;
                    }
                }
            }
            MINUTE => {
                drop(guard);
                timer.consume()?;
                content.clock = clock_source.read(SystemTime::now());
                timer.set(content.clock.next_tick.as_nanos() as u64)?;

                for screen in state.screens.values_mut() {
                    screen.invalidate_clock();
                }
            }
            _ => unreachable!(),
        }
    }

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("panel: {error}");
        std::process::exit(1)
    }
}
