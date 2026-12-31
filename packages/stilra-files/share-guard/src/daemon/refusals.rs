//! A connection the firewall dropped. The networks are read again at once,
//! so a stale ZeroTier or NetworkManager read heals before the person's
//! next try; a source that stays refused is kept as the owners' last
//! attempt with the closed reason.
use std::{collections::BTreeSet, io};
use stilra_samba_admin::{uid_of, view};
use stilra_share_guard::refusal::{self, Refusal};

use super::state::Guard;
use crate::tools;

impl Guard {
    /// Bounded by the log rule's rate limit (10 a minute).
    pub fn refused(&mut self, refused: &Refusal) -> io::Result<()> {
        self.joined = None;
        self.refresh()?;
        let Some(reason) = refusal::reason(refused, &self.allowed) else {
            let text = format!(
                "{} on {} is admitted after reading the networks again",
                refused.ip, refused.interface
            );
            tools::journal("stilra-share-guard", &text, &[]);
            return Ok(());
        };
        // Only sharing owners: nothing else has a view that shows it.
        let owners: BTreeSet<u32> = self
            .exports
            .iter()
            .filter(|e| !e.people().is_empty())
            .filter_map(|e| uid_of(&e.owner))
            .collect();
        let mut changed = false;
        for owner in owners {
            changed |= crate::attempts::note_locked(owner, "", refused.ip, reason);
        }

        if changed && let Err(error) = view::publish() {
            stilra_log::warn!(
                "refusals",
                error = error,
                "owner view publish failed after refusal"
            );
        }
        Ok(())
    }
}
