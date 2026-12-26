use super::{Card, Popup, Revision, TimedOverlay, run_commands};
use crate::{
    CommandSocket, ServiceHandle,
    overlay::Result,
    pulse::{self, AudioEvent, LazyClient},
};

use std::{cell::RefCell, io, time::Duration};
use stilra_sys::time::monotonic_ns;

mod work;
use work::Work;

const AUDIO_TIMEOUT: Duration = Duration::from_secs(3);

fn audio_deadline() -> u64 {
    let timeout = AUDIO_TIMEOUT / stilra_os_api::time::scale();
    monotonic_ns().saturating_add(timeout.as_nanos() as u64)
}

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
            work: Work::new(),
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
                Request::Audio(command) => {
                    let revision = state.popup.request();
                    state.audio_command(revision, command);
                }
                Request::SourceMute(card) => {
                    let revision = state.popup.request();
                    state.source_command(revision, card);
                }
                Request::Show(reading) => state.popup.show(reading),
                Request::Ignore => {}
            }
        };

        run_commands(session, first, socket, handle, |window| {
            let mut state = state.borrow_mut();
            let now = monotonic_ns();
            state.expire_audio(now);

            if state.work.source_expired(now) {
                state.advance_source();
            }

            let pending = state.work.pending();
            let audio_deadline = state.work.deadline();
            let update = state.popup.update(window, pending)?;
            Ok(update.map_continue(|deadline| deadline.into_iter().chain(audio_deadline).min()))
        })
    }
}

struct AudioIndicator<'a, C, R, F> {
    name: &'a str,
    popup: Popup<R>,
    apply: F,
    audio: Option<ServiceHandle<LazyClient>>,
    work: Work<C, R>,
}

impl<C, R: Card, F: Fn(&mut pulse::Client, &C) -> io::Result<R>> AudioIndicator<'_, C, R, F> {
    fn source_command(&mut self, revision: Revision, card: fn(bool) -> R) {
        self.work.queue_source(revision, card, audio_deadline());
        self.advance_source();
    }

    fn advance_source(&mut self) {
        if !self.work.has_source() {
            return;
        }

        let retire = self.work.expire_source(monotonic_ns());
        if !retire && !self.work.has_source() {
            return;
        }
        let result = self.audio.as_ref().map_or_else(
            || Err(io::ErrorKind::NotConnected.into()),
            |audio| {
                audio.command(|audio| {
                    let client = audio.connect()?;

                    if retire {
                        client.cancel_source_mute();
                    }
                    if self.work.source_active
                        && let Some(result) = client.take_source_mute_result()
                        && let Some((revision, reading)) = self.work.source_result(result)?
                    {
                        self.popup.complete(revision, reading);
                    }

                    if !self.work.source_active
                        && self.work.has_source()
                        && client.snapshot.available
                    {
                        client.toggle_default_source_mute()?;
                        self.work.source_active = true;
                    }

                    Ok(())
                })
            },
        );

        if let Err(error) = result {
            stilra_log::warn!("app", "{}: microphone: {error}", self.name);
            self.work.clear_source();
        }
    }

    fn expire_audio(&mut self, now: u64) {
        if self.work.expire_audio(now) {
            stilra_log::warn!("app", "{}: audio snapshot timed out", self.name);
        }
    }

    fn audio_command(&mut self, revision: Revision, command: C) {
        self.expire_audio(monotonic_ns());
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
                self.work.queue_audio(revision, command, audio_deadline());
                Ok(None)
            }
        });

        match reading {
            Ok(Some(reading)) => self.popup.complete(revision, reading),
            Ok(None) => {}
            Err(error) => stilra_log::warn!("app", "{}: audio: {error}", self.name),
        }
    }

    fn audio_ready(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Changed => {
                self.expire_audio(monotonic_ns());
                self.advance_source();
                let ready = self.audio.as_ref().is_some_and(|handle| {
                    handle.state(|audio| {
                        audio
                            .client()
                            .is_some_and(|client| client.snapshot.available)
                    })
                });

                if ready {
                    for (revision, command) in self.work.take_audio() {
                        self.audio_command(revision, command);
                    }
                }
            }
            AudioEvent::Disconnected(error) => {
                stilra_log::warn!("app", "{}: audio: {error}", self.name);
                self.work.disconnected();
            }
        }
    }
}
