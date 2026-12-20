use super::{
    Client, INPUTS, REPLY, SERVER,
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
    WriteAndRefresh(u32),
    DefaultSource(u32),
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
        self.write_source_mute(source.index, !source.muted, false)
    }

    /// Set a source and read back both the default device and its state.
    /// A newer explicit request supersedes the older confirmation.
    pub fn confirm_source_mute(&mut self, index: u32, mute: bool) -> io::Result<()> {
        if !self.snapshot.available {
            return Err(io::ErrorKind::NotConnected.into());
        }

        self.write_source_mute(index, mute, true)
    }

    fn write_source_mute(
        &mut self,
        index: u32,
        mute: bool,
        refresh_default: bool,
    ) -> io::Result<()> {
        let (_, args) = self.device_request(Some(index), DeviceChange::Mute(mute))?;
        let tag = self.wire.send(SET_SOURCE_MUTE, &args)?;
        let phase = if refresh_default {
            Phase::WriteAndRefresh(index)
        } else {
            Phase::Write(index)
        };
        self.source_mute.pending = Some((tag, phase));
        self.source_mute.result = None;

        Ok(())
    }

    /// Forget a timed-out confirmation. Its old reply tag can no longer match a new request.
    pub fn cancel_source_mute(&mut self) {
        self.source_mute = Confirmation::default();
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
            Phase::WriteAndRefresh(index) => self.wire.send(SERVER, &[]).map(|tag| {
                self.source_mute.pending = Some((tag, Phase::DefaultSource(index)));
                false
            }),
            Phase::DefaultSource(index) | Phase::Write(index) => {
                // A panel cue also depends on which source is still the default.
                // Finish that query before accepting a device readback.
                let refreshed = matches!(phase, Phase::DefaultSource(_));
                if refreshed && let Err(error) = self.handle_reply(SERVER, fields) {
                    return Some(Err(error));
                }

                self.wire.send(INPUTS, &[]).map(|tag| {
                    self.source_mute.pending = Some((tag, Phase::Read(index)));
                    refreshed
                })
            }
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
