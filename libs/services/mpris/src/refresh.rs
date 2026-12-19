use crate::{Players, Refetch, Request};
use std::io;
use stilra_dbus::{Kind, Message};

/// Maximum consecutive invalidated refreshes before accepting the next quiet state.
const MAX_RETRIES: u8 = 8;

/// One full-property request per player. Signals advance the revision so an older
/// snapshot cannot replace state already observed from that owner.
#[derive(Debug, Default)]
pub(crate) struct Refresh {
    revision: u64,
    pending: Option<u64>,
    dirty: bool,
    retries: u8,
}

impl Refresh {
    pub(crate) fn request(&mut self, send: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        if self.pending.is_some() {
            self.dirty = true;
            return Ok(());
        }

        send()?;
        self.pending = Some(self.revision);
        self.dirty = false;

        Ok(())
    }

    pub(crate) fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.dirty |= self.pending.is_some();
    }

    /// Returns whether the reply is current and whether another request is needed.
    fn finish(&mut self) -> (bool, bool) {
        let current = self.pending.take() == Some(self.revision);
        let dirty = std::mem::take(&mut self.dirty);

        if current {
            self.retries = 0;
        } else if dirty {
            if self.retries >= MAX_RETRIES {
                self.retries = 0;
                return (true, false);
            }
            self.retries += 1;
        }

        (current, dirty)
    }
}

impl Players {
    /// The reply tracker has already checked the sender. Release the slot on errors
    /// too; only changes observed while it was pending require another request.
    pub(crate) fn complete_snapshot(
        &mut self,
        request: Request,
        message: &Message,
    ) -> (bool, Option<Refetch>) {
        let mut current = message.kind == Kind::Return;
        let refetch = if request.application {
            None
        } else {
            let Some(player) = self
                .players
                .get_mut(&request.name)
                .filter(|player| player.owner == request.owner)
            else {
                return (false, None);
            };
            let (unchanged, again) = player.refresh.finish();
            current &= unchanged;

            again.then(|| Refetch {
                name: request.name.clone(),
                owner: request.owner.clone(),
            })
        };

        (current && self.handle_snapshot(request, message), refetch)
    }
}

#[cfg(test)]
mod tests;
