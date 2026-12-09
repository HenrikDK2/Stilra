//! `wm-calibrate card`: the numbered fullscreen test card behind `stilra hdr compare`.
//!
//! The surface carries no color description, so the desktop shows it through its SDR
//! path in SDR mode and in HDR mode alike. Protocol on stdout, one line each, times in
//! Unix milliseconds: `shown MS WxH`, `ready MS`, `answer ID VALUE MS`, then `done MS`
//! or `aborted MS` (exit status 3). `--dump-layout W H` prints the regions and their
//! codes without opening a window.

mod layout;
mod paint;
mod questions;

use crate::Result;
use crate::pattern::Canvas;
use layout::{Fill, Layout};
use questions::{Entry, QUESTIONS, key_char};
use std::{
    ffi::OsString,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use stilra_app::{Action, App, Model, OutputMemory, Size};

const KEY_ESCAPE: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const USAGE: &str = "usage: wm-calibrate card [--label TEXT] [--settle SECONDS] [--no-questions] \
    | wm-calibrate card --dump-layout WIDTH HEIGHT";

struct Options {
    label: String,
    settle: Duration,
    ask: bool,
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

/// `rect NAME X Y W H R G B` for solid regions, `lines NAME X Y W H PERIOD` for patterns.
fn dump(width: usize, height: usize) {
    for region in Layout::new(width, height).regions {
        let rect = region.rect;
        let place = format!(
            "{} {} {} {} {}",
            region.name, rect.x, rect.y, rect.width, rect.height
        );

        match region.fill {
            Fill::Solid(color) => {
                println!(
                    "rect {place} {} {} {}",
                    color >> 16 & 255,
                    color >> 8 & 255,
                    color & 255
                );
            }
            Fill::Lines { period } => println!("lines {place} {period}"),
        }
    }
}

enum Command {
    Show(Options),
    Dump(usize, usize),
}

struct Card {
    options: Options,
    started: Instant,
    index: usize,
    entry: Entry,
    shown: Option<(usize, usize)>,
    ready_reported: bool,
    aborted: bool,
}

impl Card {
    fn remaining(&self) -> Duration {
        self.options.settle.saturating_sub(self.started.elapsed())
    }

    fn question(&self) -> Option<&'static questions::Question> {
        self.options
            .ask
            .then(|| QUESTIONS.get(self.index))
            .flatten()
    }
}

impl Model for Card {
    fn closed(&mut self) {
        self.aborted = true;
    }

    fn animate(&mut self) -> bool {
        !self.remaining().is_zero()
    }

    fn key(&mut self, code: u32) -> Action {
        if code == KEY_ESCAPE {
            self.aborted = true;
            return Action::Close;
        }

        let Some(question) = self.question().filter(|_| self.remaining().is_zero()) else {
            return Action::Keep;
        };

        if code == KEY_BACKSPACE {
            self.entry.clear();
        } else if let Some(answer) =
            key_char(code).and_then(|key| self.entry.press(question.input, key))
        {
            println!("answer {} {answer} {}", question.id, unix_ms());
            self.index += 1;

            if self.index == QUESTIONS.len() {
                return Action::Close;
            }
        }

        Action::Redraw
    }

    fn paint(&mut self, size: Size, memory: &mut OutputMemory) {
        let (width, height) = (size.width as usize, size.height as usize);

        if self.shown != Some((width, height)) {
            self.shown = Some((width, height));
            println!("shown {} {width}x{height}", unix_ms());
        }

        let remaining = self.remaining();

        if remaining.is_zero() && !self.ready_reported {
            self.ready_reported = true;
            println!("ready {}", unix_ms());
        }

        let status = match self.question() {
            _ if !remaining.is_zero() => format!("settling, wait {} s", remaining.as_secs() + 1),
            Some(question) => format!(
                "Q{}/{} {}{}",
                self.index + 1,
                QUESTIONS.len(),
                question.prompt,
                if self.entry.typed.is_empty() {
                    String::new()
                } else {
                    format!("  [{}]", self.entry.typed)
                }
            ),
            None => "test card".to_owned(),
        };

        let mut canvas = Canvas {
            pixels: memory,
            width,
            height,
        };

        let layout = Layout::new(width, height);

        paint::paint(
            &mut canvas,
            &layout,
            [&self.options.label, &status, ""],
            "Escape aborts, Backspace clears typed digits",
        );
    }
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Command> {
    let mut options = Options {
        label: "test card".into(),
        settle: Duration::ZERO,
        ask: true,
    };

    let text = |args: &mut dyn Iterator<Item = OsString>| {
        args.next()
            .and_then(|value| value.into_string().ok())
            .ok_or_else(|| format!("missing value\n{USAGE}"))
    };

    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--label") => {
                options.label = text(&mut args)?.replace(|c: char| !c.is_ascii() || c < ' ', "?")
            }
            Some("--settle") => {
                let seconds: f64 = text(&mut args)?.parse().map_err(|_| "bad --settle")?;
                options.settle =
                    Duration::try_from_secs_f64(seconds).map_err(|_| "bad --settle")?;
            }
            Some("--no-questions") => options.ask = false,
            Some("--dump-layout") => {
                let mut size = || {
                    text(&mut args)?
                        .parse::<usize>()
                        .map_err(|_| "bad size".to_owned())
                };

                let (width, height) = (size()?, size()?);

                return Ok(Command::Dump(width.max(64), height.max(64)));
            }
            _ => return Err(USAGE.into()),
        }
    }

    Ok(Command::Show(options))
}

stilra_app::shell_client!(State, Card);

pub fn run(args: impl Iterator<Item = OsString>) -> Result<()> {
    let options = match parse(args)? {
        Command::Show(options) => options,
        Command::Dump(width, height) => {
            dump(width, height);
            return Ok(());
        }
    };

    let app =
        App::fullscreen_keyboard("wm-calibrate-card", "Test card", Size::new(640, 480)).animate();
    let card = State::run(app, |_, _, _| Card {
        options,
        started: Instant::now(),
        index: 0,
        entry: Entry::default(),
        shown: None,
        ready_reported: false,
        aborted: false,
    })?;

    if card.aborted {
        println!("aborted {}", unix_ms());
        std::process::exit(3);
    }

    println!("done {}", unix_ms());

    Ok(())
}
