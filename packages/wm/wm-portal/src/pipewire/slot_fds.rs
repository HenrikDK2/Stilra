//! Buffer slot fds the client node names by [`FdToken`] in PortBuffers.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use stilra_pipewire::node::FdToken;

/// Duplicated slot fds by token.
///
/// The node offers the current slots again on every buffer negotiation
/// without asking, so the current table lives until the next
/// [`replace`](Self::replace). A replaced table is kept as retired until
/// the outbox that may still name its tokens has been sent. Tokens are
/// never reused, so a stale token cannot name a newer fd.
#[derive(Default)]
pub(crate) struct SlotFds {
    current: Vec<(FdToken, OwnedFd)>,
    retired: Vec<(FdToken, OwnedFd)>,
    next_token: u64,
}

impl SlotFds {
    /// Duplicates `fd` into a new table under construction.
    pub(crate) fn duplicate(
        &mut self,
        fd: BorrowedFd<'_>,
        table: &mut Vec<(FdToken, OwnedFd)>,
    ) -> io::Result<FdToken> {
        let token = FdToken(self.next_token);

        table.push((token, fd.try_clone_to_owned()?));
        self.next_token += 1;

        Ok(token)
    }

    /// Makes `table` current; the previous table stays reachable until
    /// [`release_retired`](Self::release_retired).
    pub(crate) fn replace(&mut self, table: Vec<(FdToken, OwnedFd)>) {
        let previous = std::mem::replace(&mut self.current, table);

        self.retired.extend(previous);
    }

    /// Closes retired fds once no unsent message can name them.
    pub(crate) fn release_retired(&mut self) {
        self.retired.clear();
    }

    /// The fd behind `token`, current or retired.
    pub(crate) fn get(&self, token: FdToken) -> Option<BorrowedFd<'_>> {
        self.current
            .iter()
            .chain(&self.retired)
            .find(|(candidate, _)| *candidate == token)
            .map(|(_, fd)| fd.as_fd())
    }
}
