use super::{Card, Popup, TimedOverlay, run_commands};
use crate::{
    CommandSocket, ServiceHandle,
    overlay::Result,
    pulse::{self, AudioEvent, LazyClient},
};

use std::{cell::RefCell, collections::VecDeque, io, ops::ControlFlow, time::Duration};
use stilra_sys::time::monotonic_ns;

const SOURCE_TIMEOUT: Duration = Duration::from_secs(3);
/// Command policy for a card. Audio commands wait for the first Pulse snapshot.
///
/// ```ignore
/// overlay.run_with_audio(first, |command| match command {
///     Command::Mute => Request::Audio(command),
///     Command::Layout(name) => Request::Show(Reading::Layout(name)),
/// }, audio::apply)?;
/// ```
pub enum Request<C, R> {
    Audio(C),
    /// Toggle the default microphone and build a card from the server readback.
    SourceMute(fn(bool) -> R),
    Show(R),
    Ignore,
}

impl TimedOverlay<'_> {
    pub fn run_with_audio<C: std::fmt::Display + std::str::FromStr, R: Card>(
        self,
        first: C,
        policy: impl FnMut(C) -> Request<C, R>,
        apply: impl Fn(&mut pulse::Client, &C) -> io::Result<R>,
    ) -> Result<()> {
        CommandSocket::serve(&format!("{}.sock", self.name), first, |first, socket| {
            self.show(first, socket, policy, apply)
        })
    }

    fn show<C: std::str::FromStr, R: Card>(
        self,
        first: C,
        socket: CommandSocket,
        policy: impl FnMut(C) -> Request<C, R>,
        apply: impl Fn(&mut pulse::Client, &C) -> io::Result<R>,
    ) -> Result<()> {
        let state;
        let policy = RefCell::new(policy);
        let mut session = self.open()?;
        state = RefCell::new(AudioIndicator {
            name: self.name,
            popup: Popup::new(self.duration, self.centered_glyph),
            apply,
            audio: None,
            waiting: Vec::new(),
            source: VecDeque::new(),
            source_active: false,
            source_deadline: None,
        });

        if let Some(path) = pulse::path() {
            state.borrow_mut().audio =
                Some(session.runtime.attach(LazyClient::new(path), |_, event| {
                    state.borrow_mut().audio_ready(event);
                    Ok(())
                })?);
        }

        let handle = |command| {
            let mut state = state.borrow_mut();

            match policy.borrow_mut()(command) {
                Request::Audio(command) => state.audio_command(command),
                Request::SourceMute(card) => state.source_command(card),
                Request::Show(reading) => state.popup.show(reading),
                Request::Ignore => {}
            }
        };

        run_commands(session, first, socket, handle, |window| {
            let mut state = state.borrow_mut();
            let source_deadline = state.source_deadline;

            if source_deadline.is_some_and(|deadline| monotonic_ns() >= deadline) {
                return Ok(ControlFlow::Break(()));
            }

            let pending = !state.waiting.is_empty() || source_deadline.is_some();
            let update = state.popup.update(window, pending)?;
            Ok(
                update.map_continue(|deadline| match (deadline, source_deadline) {
                    (Some(popup), Some(source)) => Some(popup.min(source)),
                    (popup, source) => popup.or(source),
                }),
            )
        })
    }
}

struct AudioIndicator<'a, C, R, F> {
    name: &'a str,
    popup: Popup<R>,
    apply: F,
    audio: Option<ServiceHandle<LazyClient>>,
    waiting: Vec<C>,
    source: VecDeque<fn(bool) -> R>,
    source_active: bool,
    source_deadline: Option<u64>,
}

impl<C, R: Card, F: Fn(&mut pulse::Client, &C) -> io::Result<R>> AudioIndicator<'_, C, R, F> {
    fn source_command(&mut self, card: fn(bool) -> R) {
        let timeout = SOURCE_TIMEOUT / stilra_os::time::scale();
        self.source_deadline = Some(monotonic_ns().saturating_add(timeout.as_nanos() as u64));
        self.source.push_back(card);
        self.advance_source();
    }

    fn advance_source(&mut self) {
        if self.source.is_empty() {
            return;
        }

        let result = self.audio.as_ref().map_or_else(
            || Err(io::ErrorKind::NotConnected.into()),
            |audio| {
                audio.command(|audio| {
                    let client = audio.connect()?;

                    if let Some(result) = client.take_source_mute_result() {
                        self.source_active = false;

                        if let Some(card) = self.source.pop_front() {
                            self.popup.show(card(result?));
                        }
                    }

                    if !self.source_active && !self.source.is_empty() && client.snapshot.available {
                        client.toggle_default_source_mute()?;
                        self.source_active = true;
                    }

                    Ok(())
                })
            },
        );

        if let Err(error) = result {
            stilra_log::warn!("app", "{}: microphone: {error}", self.name);
            self.source.clear();
            self.source_active = false;
        }

        if self.source.is_empty() {
            self.source_deadline = None;
        }
    }

    fn audio_command(&mut self, command: C) {
        let Some(audio) = &self.audio else {
            stilra_log::warn!("app", "{}: no Pulse server", self.name);
            return;
        };

        let reading = audio.command(|audio| {
            let Ok(client) = audio.connect() else {
                stilra_log::warn!("app", "{}: no Pulse server", self.name);
                return Ok(None);
            };

            if client.snapshot.available {
                (self.apply)(client, &command).map(Some)
            } else {
                self.waiting.push(command);
                Ok(None)
            }
        });

        match reading {
            Ok(Some(reading)) => self.popup.show(reading),
            Ok(None) => {}
            Err(error) => stilra_log::warn!("app", "{}: audio: {error}", self.name),
        }
    }

    fn audio_ready(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Changed => {
                self.advance_source();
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
                stilra_log::warn!("app", "{}: audio: {error}", self.name);
                self.waiting.clear();
                self.source.clear();
                self.source_active = false;
                self.source_deadline = None;
            }
        }
    }
}
