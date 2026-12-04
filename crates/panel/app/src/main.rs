#![forbid(unsafe_code)]
mod buffer;
mod config;
mod dock;
mod input;
mod paint;
mod protocol;
mod providers;
mod screen;
mod theme;
mod widgets;

use screen::Screen;
use std::{collections::BTreeMap, error::Error, os::fd::AsFd};
use wayland_client::{
    Connection,
    protocol::{
        wl_compositor::WlCompositor, wl_keyboard::WlKeyboard, wl_pointer::WlPointer,
        wl_seat::WlSeat, wl_shm::WlShm,
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;
use wm_sys::{
    event::{Poll, Signals},
    inotify::Watch,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
#[derive(Default)]
struct State {
    measure: bool,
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

fn run() -> Result<()> {
    let path = config::path()?;
    let mut watch = path.as_deref().map(Watch::new).transpose()?;
    let mut config = config::load(path.as_deref());
    let signals = Signals::new()?;
    let conn = Connection::connect_to_env()?;
    let mut queue = conn.new_event_queue();
    let q = queue.handle();
    let _registry = conn.display().get_registry(&q, ());
    let mut state = State {
        measure: std::env::var_os("WM_PANEL_MEASURE").is_some(),
        ..State::default()
    };
    queue.roundtrip(&mut state)?;
    let compositor = state.compositor.clone().ok_or("missing wl_compositor")?;
    let shell = state.shell.clone().ok_or("missing layer shell")?;
    let shm = state.shm.clone().ok_or("missing wl_shm")?;
    let poll = Poll::new()?;
    poll.watch(conn.as_fd(), 1)?;
    poll.watch(signals.termination.as_fd(), 2)?;
    if let Some(w) = &watch {
        poll.watch(w.as_fd(), 3)?
    }
    loop {
        queue.dispatch_pending(&mut state)?;
        for (&id, screen) in &mut state.screens {
            if screen.surface.is_none() {
                screen.create(id, &compositor, &shell, &q)
            }
            screen.paint(id, &shm, &q, &config, state.measure)?;
        }
        conn.flush()?;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        match poll.wait()? {
            1 => match guard.read() {
                Ok(_) => (),
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            },
            2 => break,
            3 => {
                drop(guard);
                if watch.as_mut().unwrap().changed()? {
                    let next = config::load(path.as_deref());
                    if next != config {
                        for screen in state.screens.values_mut() {
                            screen.reload(&next, &config)
                        }
                        config = next;
                    }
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
