//! Lives in `wm_proto_base`; its tests need the whole compositor.
pub(crate) use wm_proto_base::handlers::output::output_power::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::render::direct::DirectState;
    use crate::state::State;
    use crate::state::contracts::SessionLockPresentedState as _;
    use crate::testing::{PassHarness, peer};
    use std::collections::BTreeMap;
    use stilra_wlclient::noop_core;
    use wayland_client::protocol::wl_output::WlOutput;
    use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager;
    use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_v1::ExtSessionLockV1 as Lock;
    use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1 as ClientManager;
    use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_v1::{
        Mode, ZwlrOutputPowerV1 as ClientPower,
    };

    #[derive(Default)]
    struct Probe {
        globals: BTreeMap<String, u32>,
    }

    peer::record_globals!(Probe);
    noop_core!(Probe: WlOutput, ClientManager, ClientPower, LockManager, Lock);

    #[stilra_unit::test]
    fn output_power_set_mode_ignored_while_locked() {
        let (harness, stream) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let mut client = peer::Peer::<Probe>::new(stream);
        let mut pump = |c: &mut peer::Peer<Probe>, s: &mut State| {
            c.dispatch();
            display.dispatch_clients(s).unwrap();
            display.flush_clients().unwrap();
            c.dispatch();
        };
        pump(&mut client, &mut state);

        let output: WlOutput = client.bind_default();
        let mgr: ClientManager = client.bind_default();
        let pwr = mgr.get_output_power(&output, &client.queue.handle(), ());
        pump(&mut client, &mut state);
        assert!(state.session.idle.outputs_off.is_empty());

        // While locked, SetMode(Off) must be ignored so the lock screen cannot be blacked out.
        let lock = client
            .bind_default::<LockManager>()
            .lock(&client.queue.handle(), ());
        pump(&mut client, &mut state);
        assert!(state.session.lock.locked());

        pwr.set_mode(Mode::Off);
        pump(&mut client, &mut state);
        assert!(
            state.session.idle.outputs_off.is_empty(),
            "SetMode(Off) while locked must not power off output"
        );

        // Once unlocked, SetMode(Off) works normally.
        state.prepare_present();
        state.clock.seq += 1;
        let seq = state.clock.seq;
        state.lock_frame_shown(seq);
        pump(&mut client, &mut state);
        lock.unlock_and_destroy();
        pump(&mut client, &mut state);
        assert!(!state.session.lock.locked());

        pwr.set_mode(Mode::Off);
        pump(&mut client, &mut state);
        assert_eq!(state.session.idle.outputs_off.len(), 1);

        // While locked again, SetMode(On) is also ignored.
        let _lock2 = client
            .bind_default::<LockManager>()
            .lock(&client.queue.handle(), ());
        pump(&mut client, &mut state);
        assert!(state.session.lock.locked());

        pwr.set_mode(Mode::On);
        pump(&mut client, &mut state);
        assert_eq!(
            state.session.idle.outputs_off.len(),
            1,
            "SetMode(On) while locked must also be ignored"
        );
    }
}
