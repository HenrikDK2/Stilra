//! Indicator popup: shows volume, brightness and state changes, then hides itself.
//!
//! The first `osd <command>` becomes the indicator and serves a socket; later commands
//! update it. It exits when the popup hides.

use crate::{
    app::{App, Result},
    audio, brightness,
    command::Command,
    reading::Reading,
};

use std::{cell::RefCell, ops::ControlFlow, time::Duration};
use stilra_app::{
    CommandSocket, Runtime, ServiceHandle,
    pulse::{self, AudioEvent, LazyClient},
};

use stilra_backlight::Backlight;
use stilra_sys::{event::Signals, time::monotonic_ns};
use stilra_ui::{Brush, Look, Rect, Text, widgets::Indicator as IndicatorCard};
use stilra_wlclient::{
    Size,
    layer::{Anchor, Layer, LayerSurface},
};

/// How long the popup stays after the last change.
const VISIBLE: Duration = Duration::from_millis(1500);

/// Gap between the popup and the bottom screen edge, in logical pixels.
const BOTTOM_MARGIN: i32 = 64;

/// Caps Lock LED directories, replaceable for tests.
const LED_ROOT_VARIABLE: &str = "OSD_LED_ROOT";
const DEFAULT_LED_ROOT: &str = "/sys/class/leds";

struct Indicator {
    visible: Option<(Reading, u64)>,
    look: Look,
    text: Text,
    dirty: bool,
    audio: Option<ServiceHandle<LazyClient>>,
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
    fn new() -> Self {
        let look = Look::load();
        Self {
            visible: None,
            text: Text::from_look(&look),
            look,
            dirty: false,
            audio: None,
            waiting: Vec::new(),
            backlight: None,
        }
    }

    fn show(&mut self, reading: Reading) {
        let duration = VISIBLE / stilra_os::time::scale();
        self.visible = Some((
            reading,
            monotonic_ns().saturating_add(duration.as_nanos() as u64),
        ));
        self.dirty = true;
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
        let Some(audio) = &self.audio else {
            eprintln!("osd: no Pulse server");
            return;
        };

        let reading = audio.command(|audio| {
            let Ok(client) = audio.connect() else {
                eprintln!("osd: no Pulse server");
                return Ok(None);
            };

            if client.snapshot.available {
                audio::apply(client, &command).map(Some)
            } else {
                self.waiting.push(command);
                Ok(None)
            }
        });

        match reading {
            Ok(Some(reading)) => self.show(reading),
            Ok(None) => {}
            Err(error) => eprintln!("osd: audio: {error}"),
        }
    }

    fn audio_ready(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Changed => {
                let ready = self.audio.as_ref().is_some_and(|handle| {
                    handle.state(|audio| {
                        audio
                            .client()
                            .is_some_and(|client| client.snapshot.available)
                    })
                });

                if ready {
                    for command in std::mem::take(&mut self.waiting) {
                        self.audio_command(command);
                    }
                }
            }
            AudioEvent::Disconnected(error) => {
                eprintln!("osd: audio: {error}");
                self.waiting.clear();
            }
        }
    }

    fn update(&mut self, app: &mut App) -> Result<ControlFlow<(), Option<u64>>> {
        if app.closed {
            return Ok(ControlFlow::Break(()));
        }

        let Some((reading, deadline)) = &self.visible else {
            return Ok(if self.waiting.is_empty() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(None)
            });
        };

        if monotonic_ns() >= *deadline {
            return Ok(ControlFlow::Break(()));
        }

        if std::mem::take(&mut self.dirty) {
            app.invalidate();
        }

        let (text, theme) = (&mut self.text, &self.look.theme);
        app.draw(|painter, size| {
            let caption = reading.caption();
            let mut card = IndicatorCard::new(&caption);

            if let Some(icon) = reading.icon() {
                card = card.icon(icon);
            }

            if let Some(level) = reading.level() {
                card = card.level(level);
            }

            let rect = Rect::new(0, 0, size.width as i32, size.height as i32);
            card.paint(&mut Brush::new(painter, text, theme), rect, 0);
        })?;

        Ok(ControlFlow::Continue(Some(*deadline)))
    }
}

pub fn run(first: Command, socket: CommandSocket) -> Result<()> {
    let signals = Signals::new()?;
    let (width, height) = IndicatorCard::SIZE;
    let role = LayerSurface::builder(Layer::Overlay)
        .namespace("osd")
        .anchor(Anchor::Bottom)
        .size(Size::new(width, height))
        .margin(0, 0, BOTTOM_MARGIN, 0)
        .exclusive_zone(-1)
        .input_passthrough();
    let (source, mut app) = App::connect(role, false)?;
    let indicator = RefCell::new(Indicator::new());
    let mut runtime = Runtime::new(source)?;
    runtime.on_readable(&signals.termination, |_, _| Ok(false))?;

    if let Some(path) = pulse::path() {
        indicator.borrow_mut().audio =
            Some(runtime.attach(LazyClient::new(path), |_, event| {
                indicator.borrow_mut().audio_ready(event);
                Ok(())
            })?);
    }

    runtime.attach(socket, |_, line| {
        if let Ok(command) = Command::from_line(&line) {
            indicator.borrow_mut().handle(command);
        }

        Ok(())
    })?;
    indicator.borrow_mut().handle(first);

    runtime.run_until(&mut app, |app| indicator.borrow_mut().update(app))
}
