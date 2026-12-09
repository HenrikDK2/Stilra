mod card;
mod color;
mod config;
mod desktop_gamut;
mod font;
mod pattern;
mod sdr_match;
mod step;

use std::error::Error;

use step::Step;
use stilra_app::{Action, App, Model, OutputMemory, Size};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Linux evdev key codes this tool reacts to.
const KEY_ESCAPE: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;

/// Starting values: SDR/paper white nits, peak nits, black thousandths of a nit.
const INITIAL_VALUES: [i32; 3] = [300, 1000, 50];
stilra_app::shell_client!(State, Calibration);

struct Calibration {
    save: bool,
    step: Step,
    /// Paper white nits, peak nits, and black level in thousandths of a nit.
    values: [i32; 3],
    color: color::Color,
    /// The desktop's SDR gamut options, for the SDR-match preview.
    gamut: stilra_color::Options,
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

        pattern::paint(
            memory,
            width,
            height,
            self.step,
            self.values,
            self.color.pq,
            self.gamut,
        );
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

fn run(args: std::env::ArgsOs) -> Result<()> {
    let mut args = args.collect::<Vec<_>>().into_iter();

    if args.as_slice().first().is_some_and(|word| word == "card") {
        args.next();

        return card::run(args);
    }

    let options = config::Options::parse(args)?;
    let app = App::fullscreen_keyboard("wm-calibrate", "Output calibration", Size::new(640, 480));
    let model = State::run(app, |globals, surface, queue| Calibration {
        save: false,
        step: Step::SdrMatch,
        values: INITIAL_VALUES,
        color: color::configure_color(globals.list(), surface, queue),
        gamut: desktop_gamut::options(),
    })?;

    if model.save {
        options.finish(model.values)?;
    }

    Ok(())
}

fn main() {
    stilra_app::cli("wm-calibrate", run);
}
