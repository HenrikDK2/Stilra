//! Sound server state and commands of the panel.

use crate::{Apps, Audio, AudioCommand, Media, Running, apps};
use std::{io, path::PathBuf};
use stilra_pulse::{Kept, Session, SessionEvent};

/// Connections to the session manager told apart for the event loop.
const SESSION_KEYS: u32 = 1 << 20;

impl Media {
    pub fn audio(&self) -> &Audio {
        self.pulse
            .as_ref()
            .and_then(stilra_pulse::Link::current)
            .unwrap_or(&self.unavailable)
    }

    /// Only a user change of the default microphone needs a cue.
    pub fn mute_source(&mut self, index: u32, mute: bool, cue: bool) -> io::Result<()> {
        if cue
            && let Some(source) = self.audio().default_source()
            && source.index == index
            && source.muted != mute
        {
            let name = source.name.clone();
            let client = self
                .pulse
                .as_mut()
                .and_then(|link| link.client.as_mut())
                .ok_or(io::ErrorKind::NotConnected)?;
            client.confirm_source_mute(index, mute)?;
            self.pending_mute = Some((index, name, mute));
            return Ok(());
        }

        if self
            .pending_mute
            .as_ref()
            .is_some_and(|(id, _, _)| *id == index)
        {
            self.pending_mute = None;
        }
        self.audio_command(AudioCommand::SourceMute { index, mute })
    }

    pub(crate) fn confirmed_mute(&mut self) -> Option<bool> {
        let client = self.pulse.as_mut()?.client.as_mut();
        let Some(client) = client else {
            self.pending_mute = None;
            return None;
        };
        let result = client.take_source_mute_result();
        let (index, name, expected) = self.pending_mute.as_ref()?;
        let source = client.snapshot.default_source();
        if source.is_none_or(|input| input.index != *index || input.name != *name) {
            self.pending_mute = None;
            return None;
        }
        let muted = result?.ok();
        let changed = muted == Some(*expected) && muted == source.map(|input| input.muted);
        self.pending_mute = None;
        muted.filter(|_| changed)
    }

    pub fn audio_command(&mut self, command: AudioCommand) -> io::Result<()> {
        self.pulse
            .as_mut()
            .ok_or(io::ErrorKind::NotConnected)?
            .command(command)
    }

    pub fn apps(&self) -> &Apps {
        &self.apps
    }

    /// Uses the PipeWire daemon at `path` instead of the session's own.
    pub fn with_session_at(mut self, path: PathBuf) -> Self {
        self.session_path = Some(path);
        self
    }

    /// Starts or ends following applications for the sound card. Closed, only streams are
    /// followed, as before.
    pub fn show_apps(&mut self, open: bool) {
        if self.apps.open() == open {
            return;
        }

        // A drag can end with the list.
        self.send_app_levels();
        self.apps.set_open(open);

        if let Some(client) = self.pulse.as_mut().and_then(|link| link.client.as_mut())
            && let Err(error) = client.watch_apps(open)
        {
            stilra_log::warn!("app", "sound applications: {error}");
        }

        if !open {
            self.with_session(|session, answers| session.finish(answers));
        }
    }

    /// The applications that run now. True when the list changed.
    pub fn set_running(&mut self, running: Vec<Running>) -> bool {
        let audio = self
            .pulse
            .as_ref()
            .and_then(stilra_pulse::Link::current)
            .unwrap_or(&self.unavailable);
        let changed = self.apps.set_running(running, audio);
        self.ask_levels();

        changed
    }

    pub(crate) fn follow_streams(&mut self) {
        let Some(link) = &mut self.pulse else { return };

        // A new connection after a server restart does not know that the list shows.
        if let Some(client) = &mut link.client
            && let Err(error) = client.watch_apps(self.apps.open())
        {
            stilra_log::warn!("app", "could not watch audio streams: {error}");
        }

        let audio = link.current().unwrap_or(&self.unavailable);
        for fix in self.apps.audio_changed(audio) {
            if !fix.volume.is_empty()
                && let Err(error) = self.audio_command(AudioCommand::StreamLevel {
                    index: fix.index,
                    volume: &fix.volume,
                })
            {
                stilra_log::warn!("app", "could not restore stream level: {error}");
            }

            if let Some(mute) = fix.mute
                && let Err(error) = self.audio_command(AudioCommand::StreamMute {
                    index: fix.index,
                    mute,
                })
            {
                stilra_log::warn!("app", "could not restore stream mute: {error}");
            }
        }
        self.ask_levels();
    }

    /// Sets the level or mute state of an application row, playing or silent. A silent one
    /// reaches the server with [`Media::send_app_levels`].
    pub fn set_app(&mut self, id: u32, volume: Option<u32>, muted: Option<bool>) -> io::Result<()> {
        // The app can quit between the paint and the click.
        let Some(apps::Change::Stream(index)) = self.apps.set(id, volume, muted) else {
            return Ok(());
        };

        if let Some(volume) = volume {
            self.audio_command(AudioCommand::StreamVolume { index, volume })?;
        }
        if let Some(mute) = muted {
            self.audio_command(AudioCommand::StreamMute { index, mute })?;
        }

        Ok(())
    }

    /// Hands levels set for silent apps to the server. Call it when no slider is held.
    pub fn send_app_levels(&mut self) {
        for silent in self.apps.unsent() {
            if self.audio().session_managed {
                self.with_session(|session, _| {
                    session
                        .write(&silent.app, &silent.volume, silent.muted)
                        .map(drop)
                });
                continue;
            }

            let client = self.pulse.as_mut().and_then(|link| link.client.as_mut());
            let kept =
                client.map(|client| client.set_silent(&silent.app, &silent.volume, silent.muted));
            // Otherwise the first stream gets the level.
            match kept {
                Some(Ok(Kept::Yes)) => self.apps.stored(&silent.app),
                Some(Err(error)) => {
                    stilra_log::warn!("app", "could not store silent level: {error}")
                }
                _ => {}
            }
        }
    }

    /// Asks the session manager about silent apps whose level is not known.
    fn ask_levels(&mut self) {
        if !self.apps.open() || !self.audio().session_managed {
            return;
        }

        for app in self.apps.unknown() {
            self.with_session(|session, _| session.read(&app).map(drop));
        }
    }

    /// Runs `ask` on the session connection, which opens for the first question. Without one
    /// a level stays unknown and a choice waits for the first stream.
    fn with_session(&mut self, ask: impl FnOnce(&mut Session, bool) -> io::Result<()>) {
        if self.session.is_none() && self.apps.open() {
            let session = self.session_path.as_deref().map(Session::connect);
            self.session = session.and_then(|result| match result {
                Ok(session) => Some(session),
                Err(error) => {
                    stilra_log::warn!("app", "sound session unavailable: {error}");
                    None
                }
            });
            self.session_key = (self.session_key + 1) % SESSION_KEYS;
        }

        if let Some(session) = &mut self.session {
            let result = ask(session, self.session_answers);
            if let Err(error) = &result {
                stilra_log::warn!("app", "sound session request failed: {error}");
            }
            if result.is_err() || session.idle() && !self.apps.open() {
                self.session = None;
            }
        }
    }

    /// Takes answers of the session manager. True when the list changed.
    pub(crate) fn dispatch_session(&mut self) -> bool {
        let Some(session) = &mut self.session else {
            return false;
        };

        let result = session.dispatch();
        if let Err(error) = &result {
            stilra_log::warn!("app", "sound session dispatch failed: {error}");
        }

        let events = session.take_events();

        if result.is_err() || session.idle() && !self.apps.open() {
            self.session = None;
        }
        self.session_answers |= !events.is_empty();

        for event in &events {
            match event {
                SessionEvent::Level { app, volume, muted } => {
                    self.apps.told(app, volume, *muted);
                }
                SessionEvent::Stored { app } => self.apps.stored(app),
            }
        }

        let audio = self
            .pulse
            .as_ref()
            .and_then(stilra_pulse::Link::current)
            .unwrap_or(&self.unavailable);

        !events.is_empty() && self.apps.refresh(audio)
    }
}
