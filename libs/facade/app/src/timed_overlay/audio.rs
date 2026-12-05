use super::{Card, Popup, TimedOverlay, run_commands};
use crate::{
    CommandSocket, ServiceHandle,
    overlay::Result,
    pulse::{self, AudioEvent, LazyClient},
};

use std::{cell::RefCell, io};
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
            popup: Popup::new(self.duration),
            apply,
            audio: None,
            waiting: Vec::new(),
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
                Request::Show(reading) => state.popup.show(reading),
                Request::Ignore => {}
            }
        };

        run_commands(session, first, socket, handle, |window| {
            let mut state = state.borrow_mut();
            let pending = !state.waiting.is_empty();
            state.popup.update(window, pending)
        })
    }
}

struct AudioIndicator<'a, C, R, F> {
    name: &'a str,
    popup: Popup<R>,
    apply: F,
    audio: Option<ServiceHandle<LazyClient>>,
    waiting: Vec<C>,
}

impl<C, R: Card, F: Fn(&mut pulse::Client, &C) -> io::Result<R>> AudioIndicator<'_, C, R, F> {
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
            }
        }
    }
}
