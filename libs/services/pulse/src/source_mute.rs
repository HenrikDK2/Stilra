use super::{
    Client, INPUTS, REPLY,
    command::{DeviceChange, SET_SOURCE_MUTE},
    snapshot,
    wire::Fields,
};

use std::io;

#[derive(Default)]
pub(super) struct Confirmation {
    pending: Option<(u32, Phase)>,
    result: Option<io::Result<bool>>,
}

enum Phase {
    Write(u32),
    Read(u32),
}

impl Client {
    /// Toggle the current default source and read it back after the server acknowledges.
    pub fn toggle_default_source_mute(&mut self) -> io::Result<()> {
        if !self.snapshot.available {
            return Err(io::ErrorKind::NotConnected.into());
        }

        if self.source_mute.pending.is_some() {
            return Err(io::ErrorKind::WouldBlock.into());
        }

        let source = self
            .snapshot
            .default_source()
            .ok_or(io::ErrorKind::NotFound)?;
        let index = source.index;
        let (_, args) = self.device_request(Some(index), DeviceChange::Mute(!source.muted))?;
        let tag = self.wire.send(SET_SOURCE_MUTE, &args)?;
        self.source_mute.pending = Some((tag, Phase::Write(index)));

        Ok(())
    }

    /// Take the mute state read from the server, or an error if it could not be confirmed.
    pub fn take_source_mute_result(&mut self) -> Option<io::Result<bool>> {
        self.source_mute.result.take()
    }

    pub(super) fn source_mute_reply(
        &mut self,
        command: u32,
        tag: u32,
        fields: &mut Fields<'_>,
    ) -> Option<io::Result<bool>> {
        let (expected, _) = self.source_mute.pending.as_ref()?;

        if tag != *expected {
            return None;
        }

        let (_, phase) = self.source_mute.pending.take()?;

        if command != REPLY {
            self.source_mute.result = Some(Err(io::ErrorKind::PermissionDenied.into()));
            return Some(Ok(true));
        }

        Some(match phase {
            Phase::Write(index) => self.wire.send(INPUTS, &[]).map(|tag| {
                self.source_mute.pending = Some((tag, Phase::Read(index)));
                false
            }),
            Phase::Read(index) => snapshot::devices(fields, true).map(|inputs| {
                let result = inputs
                    .iter()
                    .find(|source| source.index == index)
                    .map(|source| source.muted)
                    .ok_or_else(|| io::ErrorKind::NotFound.into());
                self.snapshot.inputs = inputs;
                self.source_mute.result = Some(result);
                true
            }),
        })
    }
}
