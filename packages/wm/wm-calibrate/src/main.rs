mod color;
mod config;
mod font;
mod pattern;
mod step;

use std::error::Error;

use step::Step;
use stilra_app::{Action, App, Model, OutputMemory, Size};
use stilra_wlclient::Window;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Linux evdev key codes this tool reacts to.
const KEY_ESCAPE: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;

/// Starting calibration values: paper white nits, peak nits, black level in thousandths of a nit.
const INITIAL_VALUES: [i32; 3] = [203, 1000, 50];
stilra_app::shell_client!(State, Calibration);

struct Calibration {
    pixels: Vec<u32>,
    save: bool,
    step: Step,
    /// Paper white nits, peak nits, and black level in thousandths of a nit.
    values: [i32; 3],
    color: color::Color,
}

impl Model for Calibration {
    fn closed(&mut self) {
        self.save = false;
    }

    fn key(&mut self, key: u32) -> Action {
        match key {
            KEY_ESCAPE => return Action::Close,
            KEY_ENTER => match self.step.next() {
                Some(next) => self.step = next,
                None => {
                    self.save = true;
                    return Action::Close;
                }
            },
            KEY_LEFT => self.adjust_value(-1),
            KEY_RIGHT => self.adjust_value(1),
            _ => return Action::Keep,
        }

        Action::Redraw
    }

    fn paint(&mut self, size: Size, memory: &mut OutputMemory) {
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

        memory.copy_pixels(0, &self.pixels);
    }
}

impl Calibration {
    /// Moves the current step's value one increment in `direction` (-1 or 1).
    fn adjust_value(&mut self, direction: i32) {
        let rule = self.step.adjust_rule();
        let value = &mut self.values[self.step.value_index()];

        *value = (*value + direction * rule.increment).clamp(rule.min, rule.max);
    }
}

fn run() -> Result<()> {
    let options = config::Options::parse()?;
    let window = Window::builder()
        .app_id("wm-calibrate")
        .title("Output calibration")
        .fullscreen();
    let app = App::window(window, Size::new(640, 480)).raw_keyboard();
    let model = State::run(app, |globals, surface, queue| Calibration {
        pixels: Vec::new(),
        save: false,
        step: Step::PaperWhite,
        values: INITIAL_VALUES,
        color: color::configure_color(globals.list(), surface, queue),
    })?;

    if model.save {
        options.finish(model.values)?;
    }

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("wm-calibrate: {error}");
        std::process::exit(1);
    }
}
