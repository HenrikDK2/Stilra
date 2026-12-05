//! Indicator popup: shows volume, brightness and state changes, then hides itself.
//!
//! The first `osd <command>` becomes the indicator and serves a socket; later commands
//! update it. It exits when the popup hides.

use crate::{
    app::{App, Result, Window},
    audio::Audio,
    brightness,
    command::Command,
    instance::Server,
    reading::Reading,
};

use std::{os::fd::AsFd, time::Duration};
use stilra_backlight::Backlight;

use stilra_sys::event::{Poll, Signals};
use stilra_ui::{
    Brush, Look, Rect, Text,
    widgets::{Indicator as IndicatorCard, TimedIndicator},
};

use stilra_wlclient::{
    Size,
    layer::{Anchor, KeyboardInteractivity},
    wayland_client::QueueHandle,
};

const TOKEN_WAYLAND: u64 = 1;
const TOKEN_TERMINATION: u64 = 2;
const TOKEN_HIDE: u64 = 3;
const TOKEN_COMMANDS: u64 = 4;
const TOKEN_AUDIO: u64 = 5;

/// How long the popup stays after the last change.
const VISIBLE: Duration = Duration::from_millis(1500);

/// Gap between the popup and the bottom screen edge, in logical pixels.
const BOTTOM_MARGIN: i32 = 64;

/// Caps Lock LED directories, replaceable for tests.
const LED_ROOT_VARIABLE: &str = "OSD_LED_ROOT";
const DEFAULT_LED_ROOT: &str = "/sys/class/leds";

struct Indicator {
    poll: Poll,
    popup: TimedIndicator<Reading>,
    look: Look,
    text: Text,
    dirty: bool,
    audio: Option<Audio>,
    /// Audio commands waiting for the Pulse snapshot.
    waiting: Vec<Command>,
    backlight: Option<Backlight>,
}

/// Caps Lock state from the keyboard LED, off when none exists.
fn caps_led() -> bool {
    let root = std::env::var(LED_ROOT_VARIABLE).unwrap_or_else(|_| DEFAULT_LED_ROOT.into());
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };

    entries.flatten().any(|entry| {
        let named = entry.file_name().to_string_lossy().ends_with("::capslock");
        let lit = std::fs::read_to_string(entry.path().join("brightness"));

        named && lit.is_ok_and(|value| value.trim() != "0")
    })
}

impl Indicator {
    fn new() -> Result<Self> {
        let look = Look::load();
        let visible = VISIBLE / stilra_os::time::scale();

        Ok(Self {
            poll: Poll::new()?,
            popup: TimedIndicator::new(visible)?,
            text: Text::from_look(&look),
            look,
            dirty: false,
            audio: None,
            waiting: Vec::new(),
            backlight: None,
        })
    }

    fn show(&mut self, reading: Reading) {
        match self.popup.show(reading) {
            Ok(()) => self.dirty = true,
            Err(error) => eprintln!("osd: could not show indicator: {error}"),
        }
    }

    /// Runs one command, or queues it until Pulse answers.
    fn handle(&mut self, command: Command) {
        match command {
            Command::VolumeUp | Command::VolumeDown | Command::Mute | Command::MicMute => {
                self.audio_command(command);
            }
            Command::BrightnessUp | Command::BrightnessDown => {
                if self.backlight.is_none() {
                    self.backlight = brightness::find();
                }

                match self
                    .backlight
                    .as_mut()
                    .map(|backlight| brightness::apply(backlight, &command))
                {
                    Some(reading) => self.show(reading),
                    None => eprintln!("osd: no backlight device"),
                }
            }
            Command::Caps(state) => self.show(Reading::Caps {
                on: state.unwrap_or_else(caps_led),
            }),
            Command::Layout(name) => self.show(Reading::Layout(name)),
            Command::Power => {}
        }
    }

    fn audio_command(&mut self, command: Command) {
        if self.audio.is_none() {
            self.audio = Audio::connect();
        }

        match &mut self.audio {
            None => eprintln!("osd: no Pulse server"),
            Some(audio) if audio.ready() => match audio.apply(&command) {
                Ok(reading) => self.show(reading),
                Err(error) => eprintln!("osd: audio: {error}"),
            },
            Some(_) => self.waiting.push(command),
        }
    }

    /// Reads Pulse packets and runs commands that waited for them.
    fn audio_ready(&mut self) {
        let Some(audio) = &mut self.audio else {
            return;
        };

        if let Err(error) = audio.dispatch() {
            eprintln!("osd: audio: {error}");
            self.audio = None;
            self.waiting.clear();

            return;
        }

        if audio.ready() {
            for command in std::mem::take(&mut self.waiting) {
                self.audio_command(command);
            }
        }
    }

    /// Keeps the Pulse socket's write interest current.
    fn watch_audio(&self) {
        if let Some(audio) = &self.audio {
            let _ =
                self.poll
                    .watch_service(audio.fd(), TOKEN_AUDIO, true, audio.wants_write(), false);
        }
    }

    /// Nothing is shown and nothing can still produce something.
    fn idle(&self) -> bool {
        self.popup.visible().is_none() && self.waiting.is_empty()
    }

    fn draw(&mut self, app: &mut App, queue: &QueueHandle<App>) -> Result<()> {
        let Some(reading) = self.popup.visible().filter(|_| self.dirty) else {
            return Ok(());
        };

        let caption = reading.caption();
        let mut card = IndicatorCard::new(&caption);

        if let Some(icon) = reading.icon() {
            card = card.icon(icon);
        }

        if let Some(level) = reading.level() {
            card = card.level(level);
        }

        let (text, theme) = (&mut self.text, &self.look.theme);
        let drawn = app.draw(queue, |painter, size| {
            let rect = Rect::new(0, 0, size.width as i32, size.height as i32);
            card.paint(&mut Brush::new(painter, text, theme), rect, 0);
        })?;
        self.dirty = !drawn;

        Ok(())
    }
}

pub fn run(first: Command, server: Server) -> Result<()> {
    let signals = Signals::new()?;
    let (mut source, mut app) = App::connect(false)?;
    let queue = source.handle();
    let mut indicator = Indicator::new()?;
    let (width, height) = IndicatorCard::SIZE;

    app.open(
        &queue,
        &Window {
            namespace: "osd",
            anchor: Anchor::Bottom,
            size: Size::new(width, height),
            bottom_margin: BOTTOM_MARGIN,
            keyboard: KeyboardInteractivity::None,
            passthrough: true,
        },
    );

    source.watch(&indicator.poll, TOKEN_WAYLAND)?;
    indicator
        .poll
        .watch(signals.termination.as_fd(), TOKEN_TERMINATION)?;
    indicator.popup.watch(&indicator.poll, TOKEN_HIDE)?;
    indicator
        .poll
        .watch(server.listener.as_fd(), TOKEN_COMMANDS)?;
    indicator.handle(first);

    loop {
        source.dispatch(&mut app)?;

        if app.closed || indicator.idle() {
            break;
        }

        indicator.draw(&mut app, &queue)?;
        indicator.watch_audio();

        let Ok(armed) = source.prepare(&indicator.poll) else {
            break;
        };

        if !armed {
            continue;
        }

        let token = indicator.poll.wait()?;

        match source.ready(token) {
            Ok(true) => continue,
            Ok(false) => (),
            Err(_) => break,
        }

        match token {
            TOKEN_TERMINATION => break,
            TOKEN_HIDE => {
                indicator.popup.expire()?;
                break;
            }
            TOKEN_COMMANDS => {
                for command in server.commands() {
                    indicator.handle(command);
                }
            }
            TOKEN_AUDIO => indicator.audio_ready(),
            _ => unreachable!(),
        }
    }

    Ok(())
}
