// Immutable shm contents allow reuse while the compositor reads the buffer.
use super::Result;
use std::{
    env, fs,
    io::{self, Write},
    os::fd::AsFd,
    path::Path,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
struct Surface {
    surface: wl_surface::WlSurface,
    buffer: wl_buffer::WlBuffer,
    started: bool,
    animate: bool,
    until_progress: Option<u32>,
    gated: bool,
}
impl Surface {
    fn frame(&self, q: &QueueHandle<Self>) {
        self.surface.attach(Some(&self.buffer), 0, 0);
        self.surface.damage(0, 0, 320, 240);
        if self.animate {
            self.surface.frame(q, ());
        }
        self.surface.commit();
    }
}
delegate_noop!(Surface: ignore wl_compositor::WlCompositor);
delegate_noop!(Surface: ignore wl_surface::WlSurface);
delegate_noop!(Surface: ignore wl_shm::WlShm);
delegate_noop!(Surface: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Surface: ignore wl_buffer::WlBuffer);
delegate_noop!(Surface: ignore wl_seat::WlSeat);
delegate_noop!(Surface: ignore xdg_toplevel::XdgToplevel);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Surface {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wl_callback::WlCallback, ()> for Surface {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if std::mem::take(&mut s.gated) {
            let mut start = String::new();
            if io::stdin().read_line(&mut start).is_err() || start.trim() != "start" {
                return;
            }
            s.frame(q);
            return;
        }
        if let Some(left) = s.until_progress.as_mut() {
            *left -= 1;
            if *left == 0 {
                println!("512 frames");
                s.until_progress = None;
            }
        }
        s.frame(q);
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Surface {
    fn event(
        _: &mut Self,
        b: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            b.pong(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for Surface {
    fn event(
        s: &mut Self,
        x: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            x.ack_configure(serial);
            if !s.started {
                s.started = true;
                s.frame(q);
            }
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for Surface {
    fn event(
        _: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(e, wl_keyboard::Event::Leave { .. }) {
            println!("leave");
        }
        if matches!(e, wl_keyboard::Event::Enter { .. }) {
            println!("enter");
        }
    }
}
pub(super) fn run() -> Result<()> {
    let conn = super::private_connection()?;
    let (globals, mut queue) = registry_queue_init::<Surface>(&conn)?;
    let q = &queue.handle();
    let comp = globals.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=1, ())?;
    let shm = globals.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
    let base = globals.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(q, 1..=1, ())?;
    seat.get_keyboard(q, ());
    let path = Path::new(&env::var("XDG_RUNTIME_DIR")?).join(format!("shm-{}", std::process::id()));
    let file = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)?;
    fs::remove_file(path)?;
    file.set_len(320 * 240 * 4)?;
    let pool = shm.create_pool(file.as_fd(), 320 * 240 * 4, q, ());
    let buffer = pool.create_buffer(0, 320, 240, 320 * 4, wl_shm::Format::Xrgb8888, q, ());
    let surface = comp.create_surface(q, ());
    let x = base.get_xdg_surface(&surface, q, ());
    let top = x.get_toplevel(q, ());
    top.set_min_size(320, 240);
    top.set_max_size(320, 240);
    surface.commit();
    io::stdout().flush()?;
    let mut state = Surface {
        surface,
        buffer,
        started: false,
        animate: matches!(
            env::args().nth(2).as_deref(),
            Some("animate" | "progress" | "gated")
        ),
        until_progress: matches!(env::args().nth(2).as_deref(), Some("progress" | "gated"))
            .then_some(512),
        gated: env::args().nth(2).as_deref() == Some("gated"),
    };
    loop {
        queue.blocking_dispatch(&mut state)?;
    }
}
