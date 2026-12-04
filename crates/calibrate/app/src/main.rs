mod color;
mod config;
mod font;
mod pattern;
mod protocol;
mod step;

use std::error::Error;
use std::os::fd::AsFd;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_seat, wl_shm, wl_surface,
};

use step::Step;
use wayland_client::{Connection, QueueHandle};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wm_sys::memory::OutputMemory;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Linux evdev key codes this tool reacts to.
const KEY_ESCAPE: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;

/// Window size used until the compositor sends a configure.
const INITIAL_SIZE: (usize, usize) = (640, 480);
/// Starting calibration values: paper white nits, peak nits, black level in thousandths of a nit.
const INITIAL_VALUES: [i32; 3] = [203, 1000, 50];
/// Buffers kept in flight; drawing waits when both are busy.
const MAX_SLOTS: usize = 2;
const BYTES_PER_PIXEL: usize = 4;

/// One shared-memory buffer and the size it was created for.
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
    /// `Some(true)` when finished and saved, `Some(false)` when cancelled.
    done: Option<bool>,
    step: Step,
    /// Paper white nits, peak nits, and black level in thousandths of a nit.
    values: [i32; 3],
    color: color::Color,
}

impl State {
    fn key(&mut self, key: u32) {
        if self.done.is_some() {
            return;
        }

        match key {
            KEY_ESCAPE => self.done = Some(false),
            KEY_ENTER => match self.step.next() {
                Some(next) => self.step = next,
                None => self.done = Some(true),
            },
            KEY_LEFT => self.adjust_value(-1),
            KEY_RIGHT => self.adjust_value(1),
            _ => return,
        }

        self.dirty = true;
    }

    /// Moves the current step's value one increment in `direction` (-1 or 1).
    fn adjust_value(&mut self, direction: i32) {
        let rule = self.step.adjust_rule();
        let value = &mut self.values[self.step.value_index()];

        *value = (*value + direction * rule.increment).clamp(rule.min, rule.max);
    }

    /// Returns a free slot of the current size, creating one if allowed.
    fn free_slot(&mut self, queue: &QueueHandle<Self>) -> Result<Option<usize>> {
        let (width, height) = self.size;

        self.slots
            .retain(|slot| slot.busy || slot.size == self.size);

        if let Some(index) = self.slots.iter().position(|slot| !slot.busy) {
            return Ok(Some(index));
        }

        if self.slots.len() >= MAX_SLOTS {
            return Ok(None);
        }

        let byte_len = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL))
            .and_then(|bytes| i32::try_from(bytes).ok())
            .ok_or("surface too large")?;
        let (memory, file) = OutputMemory::wayland_pool(byte_len as usize)?;
        let pool = self.shm.create_pool(file.as_fd(), byte_len, queue, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            (width * BYTES_PER_PIXEL) as i32,
            wl_shm::Format::Xrgb8888,
            queue,
            (),
        );

        pool.destroy();
        self.slots.push(Slot {
            memory,
            buffer,
            size: self.size,
            busy: false,
        });

        Ok(Some(self.slots.len() - 1))
    }

    fn draw(&mut self, queue: &QueueHandle<Self>) -> Result<()> {
        if !self.dirty || !self.configured {
            return Ok(());
        }

        let Some(slot_index) = self.free_slot(queue)? else {
            return Ok(());
        };

        let (width, height) = self.size;

        self.pixels.resize(width * height, 0);
        pattern::paint(
            &mut self.pixels,
            width,
            height,
            self.step,
            self.values,
            self.color.pq,
        );

        let slot = &mut self.slots[slot_index];

        slot.memory.copy_pixels(0, &self.pixels);
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface.damage(0, 0, width as i32, height as i32);
        self.surface.commit();
        slot.busy = true;
        self.dirty = false;

        Ok(())
    }
}

fn run() -> Result<()> {
    let options = config::Options::parse()?;
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let queue_handle = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&queue_handle, 1..=1, ())?;
    let shell: xdg_wm_base::XdgWmBase = globals.bind(&queue_handle, 1..=1, ())?;
    let _seat: wl_seat::WlSeat = globals.bind(&queue_handle, 3..=4, ())?;
    let shm = globals.bind(&queue_handle, 1..=1, ())?;
    let surface = compositor.create_surface(&queue_handle, ());
    let xdg: xdg_surface::XdgSurface = shell.get_xdg_surface(&surface, &queue_handle, ());
    let toplevel: xdg_toplevel::XdgToplevel = xdg.get_toplevel(&queue_handle, ());
    toplevel.set_app_id("wm-calibrate".into());
    toplevel.set_title("Output calibration".into());
    toplevel.set_fullscreen(None);
    let color = color::configure_color(&globals, &surface, &queue_handle);
    surface.commit();
    let mut state = State {
        surface,
        shm,
        keyboard: None,
        size: INITIAL_SIZE,
        slots: Vec::new(),
        pixels: Vec::new(),
        configured: false,
        dirty: true,
        done: None,
        step: Step::PaperWhite,
        values: INITIAL_VALUES,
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

        state.draw(&queue_handle)?;
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("wm-calibrate: {error}");
        std::process::exit(1);
    }
}
