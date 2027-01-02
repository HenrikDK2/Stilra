//! Lives in `wm_links`; its tests need the whole compositor.

pub(crate) use wm_links::shortcuts::PortalShortcuts;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_links::shortcuts::Scope;

pub(crate) use wm_links::shortcuts::ShortcutOwners;

#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use stilra_protocols::server::share::wm_share_v1::WmShareV1;
#[cfg(feature = "unit-tests")]
use wm_core::config::Combo;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::{capture::share::Bind, handlers::session::session_lock::session_changed};
    use std::{io::Read, os::unix::net::UnixStream, sync::Arc, time::Duration};

    #[stilra_unit::test]
    fn held_global_shortcut_is_released_when_locked_without_timestamp_leak() {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let mut handle = display.handle();
        let (server, mut portal_peer) = UnixStream::pair().unwrap();
        portal_peer
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let portal = handle
            .insert_client(server, Arc::new(crate::spawn::PortalPeer))
            .unwrap();
        let bind = portal
            .create_resource::<WmShareV1, _, State>(
                &handle,
                5,
                wm_capture_proto::Data(Arc::new(Bind::default())),
            )
            .unwrap();
        let combo = Combo {
            modifiers: wm_core::keymap::Mods::default(),
            key: 30,
        };
        state.bind_shortcut(&bind, "s1".into(), "a".into(), "a", Scope::Global);
        assert!(state.global_shortcut_press(1234, combo));
        assert_eq!(state.consent.share.shortcuts.held_keys(), [30]);

        // Real lock transition path (`session_changed`) must release all held shortcuts.
        state.session.lock.set_locked(true);
        session_changed(&mut state);
        assert!(state.consent.share.shortcuts.held_keys().is_empty());
        assert!(!state.portal_shortcut_release(9999, 30));

        // Defense-in-depth: even if a held entry existed while locked, release must send time == 0.
        state
            .consent
            .share
            .shortcuts
            .hold_for_test(30, &bind, "s1", "a");
        let _ = display.flush_clients();
        let mut drain = [0u8; 512];
        let _ = portal_peer.read(&mut drain);

        let sentinel: u32 = 0x1234_5678;
        assert!(state.portal_shortcut_release(sentinel, 30));
        let _ = display.flush_clients();
        let mut wire = [0u8; 256];
        let n = portal_peer.read(&mut wire).unwrap_or(0);
        assert!(n > 0, "expected release event on wire");
        assert!(
            !wire[..n].windows(4).any(|w| w == sentinel.to_ne_bytes()),
            "locked release must not leak live timestamp"
        );
    }
}
