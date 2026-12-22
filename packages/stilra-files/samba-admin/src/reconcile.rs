//! Operations that put the running state back in step with shares.conf.
//! `retry` is the owner's idempotent "try again" after a failed start.
//! `reconcile` and `publish` are root-only systemd entry points: no
//! arguments, no polkit, nothing taken from the environment.
use crate::{person, policy, state, units};
use std::path::Path;
use stilra_samba_admin::{Error, FILE, exports, runtime, runtime::Fault, view};

fn publish() {
    let _ = view::publish();
}

/// Confirm the people of the owner's shares, then marker, units and verify.
pub(super) fn retry(uid: u32) -> Result<(), Error> {
    let shares = exports().map_err(|_| Error::Unavailable)?;
    let started = person::activate(uid, &shares)
        .map_err(|_| Fault::Activate)
        .and_then(|()| units::sync(!shares.is_empty()));
    let _ = runtime::record(started.err());
    publish();
    started.map_err(|_| Error::Failed)
}

/// Before the units' marker condition: only a share list that decodes under
/// the same checks as every change decides the marker. A damaged file changes
/// nothing and says so in the journal.
pub(super) fn reconcile() -> Result<(), Error> {
    let _lock = state::lock()?;
    match exports() {
        Ok(rows) => {
            let result = if rows.is_empty() {
                units::remove_marker()
            } else {
                units::write_marker()
            };
            publish();
            result
        }
        Err(_) => {
            eprintln!("stilra-samba-admin: reconcile: shares.conf is unreadable; nothing changed");
            let _ = runtime::record(Some(Fault::Unreadable));
            publish();
            Err(Error::Unavailable)
        }
    }
}

/// After a unit started: republish every view with what runs now.
pub(super) fn republish() -> Result<(), Error> {
    view::publish().map_err(|_| Error::Failed)
}

/// The order after the new file is in place: confirm people, marker, start
/// and verify the units. Any failure puts everything back.
pub(super) fn finish(
    activate: impl FnOnce() -> Result<(), Fault>,
    start: impl FnOnce() -> Result<(), Fault>,
    undo: impl FnOnce(Fault),
) -> Result<(), Error> {
    match activate().and_then(|()| start()) {
        Ok(()) => {
            let _ = runtime::record(None);
            Ok(())
        }
        Err(fault) => {
            undo(fault);
            Err(Error::Failed)
        }
    }
}

/// Old shares.conf, then the old marker state and units, then the reason,
/// published so the owner sees "Sharing is off" instead of "Shared".
pub(super) fn undo(old: &str, was_shared: bool, fault: Fault) {
    if let Err(error) = state::replace(Path::new(FILE), old) {
        eprintln!("stilra-samba-admin: rolling back shares.conf failed: {error:?}");
    }
    if crate::units::smbd_running().unwrap_or(false) {
        let _ = policy::reload();
    }
    let restored = crate::units::sync(was_shared);
    let _ = runtime::record(Some(restored.err().unwrap_or(fault)));
    let _ = stilra_samba_admin::view::publish();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_start_only_after_people_and_any_failure_restores_everything() {
        let log = std::cell::RefCell::new(Vec::new());
        let note = |what: &'static str| {
            log.borrow_mut().push(what);
            Ok::<(), Fault>(())
        };
        let ok = finish(
            || note("activate"),
            || note("start"),
            |_| {
                let _ = note("undo");
            },
        );
        assert_eq!(ok, Ok(()));
        assert_eq!(*log.borrow(), ["activate", "start"]);
        log.borrow_mut().clear();
        // Activation fails: the units never start and the old state returns.
        let failed = finish(
            || Err(Fault::Activate),
            || note("start"),
            |fault| {
                assert_eq!(fault, Fault::Activate);
                let _ = note("undo");
            },
        );
        assert_eq!(failed, Err(Error::Failed));
        assert_eq!(*log.borrow(), ["undo"]);
        log.borrow_mut().clear();
        let down = finish(
            || note("activate"),
            || Err(Fault::Verify),
            |fault| {
                assert_eq!(fault, Fault::Verify);
                let _ = note("undo");
            },
        );
        assert_eq!(down, Err(Error::Failed));
        assert_eq!(*log.borrow(), ["activate", "undo"]);
    }
}
