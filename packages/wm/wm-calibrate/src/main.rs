mod color;
mod config;
mod font;
mod pattern;
mod protocol;
mod step;

use std::error::Error;

use step::Step;
use stilra_wlclient::{Scaling, Size, SlotRing, Source, SurfaceScale, Window};
use wayland_client::QueueHandle;
use wayland_client::protocol::{wl_compositor, wl_keyboard, wl_seat, wl_shm};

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
/// wl_compositor, xdg_wm_base and wl_shm version used.
const CORE_VERSION: u32 = 1;
/// wl_seat versions accepted: 3 adds keyboard release.
const SEAT_VERSIONS: std::ops::RangeInclusive<u32> = 3..=4;

struct State {
    shm: wl_shm::WlShm,
    scale: SurfaceScale,
    window: Window,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    size: (usize, usize),
    /// Two buffers in flight; drawing waits while both are busy.
    ring: SlotRing,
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

    fn draw(&mut self, queue: &QueueHandle<Self>) -> Result<()> {
        if !self.dirty || !self.configured {
            return Ok(());
        }

        let logical_size = Size::new(self.size.0 as u32, self.size.1 as u32);
        let buffer_size = self.scale.physical(logical_size);
        let (width, height) = (buffer_size.width as usize, buffer_size.height as usize);

        let Some(slot) = self.ring.acquire(&self.shm, queue, buffer_size)? else {
            return Ok(());
        };

        self.pixels.resize(width * height, 0);
        pattern::paint(
            &mut self.pixels,
            width,
            height,
            self.step,
            self.values,
            self.color.pq,
        );

        let surface = self.window.surface();

        slot.memory().copy_pixels(0, &self.pixels);
        slot.attach(surface);
        self.scale.place(surface, logical_size);
        surface.damage(0, 0, logical_size.width as i32, logical_size.height as i32);
        surface.commit();
        self.dirty = false;

        Ok(())
    }
}

fn run() -> Result<()> {
    let options = config::Options::parse()?;
    let (mut source, globals) = Source::<State>::connect()?;
    let queue_handle = source.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&queue_handle, CORE_VERSION)?;
    let wm_base = globals.bind(&queue_handle, CORE_VERSION)?;
    let _seat: wl_seat::WlSeat = globals.bind_range(&queue_handle, SEAT_VERSIONS)?;
    let shm = globals.bind(&queue_handle, CORE_VERSION)?;
    let scaling = Scaling::bind(&globals, &queue_handle);
    let window = Window::builder()
        .app_id("wm-calibrate")
        .title("Output calibration")
        .fullscreen()
        .build(&compositor, &wm_base, &queue_handle, ());
    let color = color::configure_color(globals.list(), window.surface(), &queue_handle);
    let scale = SurfaceScale::new(&scaling, window.surface(), &queue_handle, ());
    let mut state = State {
        scale,
        window,
        shm,
        keyboard: None,
        size: INITIAL_SIZE,
        ring: SlotRing::new(wl_shm::Format::Xrgb8888),
        pixels: Vec::new(),
        configured: false,
        dirty: true,
        done: None,
        step: Step::PaperWhite,
        values: INITIAL_VALUES,
        color,
    };

    loop {
        source.blocking_dispatch(&mut state)?;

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
