//! Which routers are asked again, and when: failed attempts back off up to a
//! cap, and a proof ages until its router has to answer again.
use std::io;
use stilra_samba_admin::devices::now;
use stilra_share_guard::limits;

use super::{Ask, Trusting};

impl Trusting {
    /// The helper changed something, maybe a new trust: routers whose
    /// attempts failed are asked again from the start.
    pub fn retry(&mut self) {
        self.proofs.retain(|_, proof| !matches!(proof, Some(None)));
        self.failures.clear();
        self.aging.forget_stale();
    }

    /// The pause ended: expired proofs and failed attempts with tries left
    /// are asked again.
    pub fn retry_failed(&mut self) -> io::Result<()> {
        self.pause.expired()?;
        if let Some(next) = self.aging.expire(now(), &mut self.proofs) {
            self.pause.after(next);
        }
        self.again();
        Ok(())
    }

    pub(super) fn again(&mut self) {
        let failures = &self.failures;
        self.proofs.retain(|ask, proof| {
            !matches!(proof, Some(None))
                || failures
                    .get(ask)
                    .is_none_or(|n| *n >= limits::PROBE_ATTEMPTS)
        });
    }

    /// The router's answer failed as often as the cap allows.
    pub(super) fn gave_up(&self, ask: &Ask) -> bool {
        self.failures
            .get(ask)
            .is_some_and(|n| *n >= limits::PROBE_ATTEMPTS)
    }

    /// The router answered: its proof counts until it is asked again.
    pub(super) fn proved(&mut self, ask: &Ask) {
        self.failures.remove(ask);
        if self.failures.is_empty() {
            self.pause.succeeded();
        }
        self.aging.proved(ask, now());
        self.pause.after(limits::REPROBE_SECS);
    }

    pub(super) fn failed(&mut self, ask: &Ask) {
        let count = self.failures.entry(ask.clone()).or_default();
        *count += 1;
        if *count < limits::PROBE_ATTEMPTS {
            self.pause.failed();
        } else {
            self.aging.give_up(ask);
        }
    }
}
