//! Sound server state and commands of the panel.

use crate::{Apps, Audio, AudioCommand, Media, Running, apps};
use std::io;
use stilra_pulse::Kept;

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

    /// Starts or ends following applications for the sound card. Closed, only streams are
    /// followed, as before.
    pub fn show_apps(&mut self, open: bool) {
        if self.apps.open() == open {
            return;
        }

        self.apps.set_open(open);

        if let Some(client) = self.pulse.as_mut().and_then(|link| link.client.as_mut())
            && let Err(error) = client.watch_apps(open)
        {
            stilra_log::warn!("app", "sound applications: {error}");
        }
    }

    /// The applications that run now. True when the list changed.
    pub fn set_running(&mut self, running: Vec<Running>) -> bool {
        let audio = self
            .pulse
            .as_ref()
            .and_then(stilra_pulse::Link::current)
            .unwrap_or(&self.unavailable);

        self.apps.set_running(running, audio)
    }

    pub(crate) fn follow_streams(&mut self) {
        let Some(link) = &mut self.pulse else { return };

        // A new connection after a server restart does not know that the list shows.
        if let Some(client) = &mut link.client {
            let _ = client.watch_apps(self.apps.open());
        }

        let audio = link.current().unwrap_or(&self.unavailable);
        for fix in self.apps.audio_changed(audio) {
            let _ = self.audio_command(AudioCommand::StreamLevel {
                index: fix.index,
                volume: &fix.volume,
            });
            let _ = self.audio_command(AudioCommand::StreamMute {
                index: fix.index,
                mute: fix.muted,
            });
        }
    }

    /// Sets the level or mute state of an application row, playing or silent.
    pub fn set_app(&mut self, id: u32, volume: Option<u32>, muted: Option<bool>) -> io::Result<()> {
        // The app can quit between the paint and the click.
        let Some(change) = self.apps.set(id, volume, muted) else {
            return Ok(());
        };

        let silent = match change {
            apps::Change::Stream(index) => {
                if let Some(volume) = volume {
                    self.audio_command(AudioCommand::StreamVolume { index, volume })?;
                }
                if let Some(mute) = muted {
                    self.audio_command(AudioCommand::StreamMute { index, mute })?;
                }
                return Ok(());
            }
            apps::Change::Silent(silent) => silent,
        };

        let kept = if self.apps.shares_entry(&silent.app) {
            Ok(Kept::No)
        } else {
            self.pulse
                .as_mut()
                .and_then(|link| link.client.as_mut())
                .ok_or(io::ErrorKind::NotConnected.into())
                .and_then(|client| client.set_silent(&silent.app, &silent.volume, silent.muted))
        };
        // Whatever the server said, the first stream gets the level.
        self.apps.choose(id, *kept.as_ref().unwrap_or(&Kept::No));

        kept.map(drop)
    }
}
