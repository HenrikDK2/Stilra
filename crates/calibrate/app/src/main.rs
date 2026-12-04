mod color;
mod config;
mod font;
mod pattern;
mod protocol;

use std::error::Error;
use std::os::fd::AsFd;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_seat, wl_shm, wl_surface,
};

use wayland_client::{Connection, QueueHandle};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wm_sys::memory::OutputMemory;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Slot {
    memory: OutputMemory,
    buffer: wl_buffer::WlBuffer,
    size: (usize, usize),
    busy: bool,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

struct State {
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    size: (usize, usize),
    slots: Vec<Slot>,
    pixels: Vec<u32>,
    configured: bool,
    dirty: bool,
    done: Option<bool>,
    step: usize,
    values: [i32; 3], // Nits, nits, and thousandths of a nit.
    color: color::Color,
}

impl State {
    fn key(&mut self, key: u32) {
        if self.done.is_some() {
            return;
        }
        match key {
            1 => self.done = Some(false),
            28 if self.step == 2 => self.done = Some(true),
            28 => self.step += 1,
            105 | 106 => {
                let (low, high, increment) =
                    [(80, 400, 1), (100, 10000, 50), (0, 1000, 50)][self.step];
                let delta = if key == 105 { -increment } else { increment };
                self.values[self.step] = (self.values[self.step] + delta).clamp(low, high);
            }
            _ => return,
        }
        self.dirty = true;
    }

    fn draw(&mut self, q: &QueueHandle<Self>) -> Result<()> {
        if !self.dirty || !self.configured {
            return Ok(());
        }
        self.slots.retain(|s| s.busy || s.size == self.size);
        let (w, h) = self.size;
        let slot = if let Some(s) = self.slots.iter_mut().find(|s| !s.busy) {
            s
        } else {
            if self.slots.len() >= 2 {
                return Ok(());
            }
            let len = w
                .checked_mul(h)
                .and_then(|n| n.checked_mul(4))
                .and_then(|n| i32::try_from(n).ok())
                .ok_or("surface too large")?;
            let (memory, file) = OutputMemory::wayland_pool(len as usize)?;
            let pool = self.shm.create_pool(file.as_fd(), len, q, ());
            let buffer = pool.create_buffer(
                0,
                w as i32,
                h as i32,
                (w * 4) as i32,
                wl_shm::Format::Xrgb8888,
                q,
                (),
            );
            pool.destroy();
            self.slots.push(Slot {
                memory,
                buffer,
                size: self.size,
                busy: false,
            });
            self.slots.last_mut().unwrap()
        };
        self.pixels.resize(w * h, 0);
        pattern::paint(
            &mut self.pixels,
            w,
            h,
            self.step,
            self.values,
            self.color.pq,
        );
        slot.memory.copy_pixels(0, &self.pixels);
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface.damage(0, 0, w as i32, h as i32);
        self.surface.commit();
        slot.busy = true;
        self.dirty = false;
        Ok(())
    }
}

fn run() -> Result<()> {
    let options = config::Options::parse()?;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&q, 1..=1, ())?;
    let shell: xdg_wm_base::XdgWmBase = globals.bind(&q, 1..=1, ())?;
    let _seat: wl_seat::WlSeat = globals.bind(&q, 3..=4, ())?;
    let shm = globals.bind(&q, 1..=1, ())?;
    let surface = compositor.create_surface(&q, ());
    let xdg: xdg_surface::XdgSurface = shell.get_xdg_surface(&surface, &q, ());
    let top: xdg_toplevel::XdgToplevel = xdg.get_toplevel(&q, ());
    top.set_app_id("wm-calibrate".into());
    top.set_title("Output calibration".into());
    top.set_fullscreen(None);
    let color = color::configure_color(&globals, &surface, &q);
    surface.commit();
    let mut state = State {
        surface,
        shm,
        keyboard: None,
        size: (640, 480),
        slots: Vec::new(),
        pixels: Vec::new(),
        configured: false,
        dirty: true,
        done: None,
        step: 0,
        values: [203, 1000, 50],
        color,
    };
    loop {
        queue.blocking_dispatch(&mut state)?;
        if let Some(save) = state.done {
            if save {
                options.finish(state.values)?;
            }
            return Ok(());
        }
        state.draw(&q)?;
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("wm-calibrate: {e}");
        std::process::exit(1);
    }
}
