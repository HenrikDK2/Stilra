mod color;
mod config;
mod font;
mod pattern;
mod protocol;
mod step;

use std::error::Error;

use step::Step;
use stilra_wlclient::{
    BufferedSurface, Scaling, Seat, Size, Source, SurfaceDamage, SurfaceScale, Window,
};

use wayland_client::QueueHandle;
use wayland_client::protocol::wl_shm;
use wayland_client::protocol::{wl_compositor, wl_seat};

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
    target: BufferedSurface,
    window: Window,
    seat: Seat<()>,
    size: (usize, usize),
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
        let Some(mut frame) =
            self.target
                .acquire(self.window.surface(), logical_size, &self.shm, queue)?
        else {
            return Ok(());
        };

        let size = frame.size();
        let (width, height) = (size.width as usize, size.height as usize);

        self.pixels.resize(width * height, 0);
        pattern::paint(
            &mut self.pixels,
            width,
            height,
            self.step,
            self.values,
            self.color.pq,
        );

        frame.pixels().0.copy_pixels(0, &self.pixels);
        frame.present(SurfaceDamage::Full);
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
    let mut seat = Seat::<()>::builder().raw_keyboard().build();
    seat.attach(globals.bind_range::<wl_seat::WlSeat, State>(&queue_handle, SEAT_VERSIONS)?);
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
        target: BufferedSurface::builder().scale(scale).build(),
        window,
        shm,
        seat,
        size: INITIAL_SIZE,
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
