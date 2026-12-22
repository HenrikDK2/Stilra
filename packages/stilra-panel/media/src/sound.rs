//! Sound server state and commands of the panel.

use crate::{Audio, AudioCommand, Media};
use std::io;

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
}
