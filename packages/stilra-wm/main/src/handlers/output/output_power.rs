//! `zwlr_output_power_manager_v1`: tools such as `wlopm` turn the output off and on.

use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::*;
use crate::state::contracts::OutputGlobalsState as _;
use crate::user_data::Data;
use wayland_protocols_wlr::output_power_management::v1::server::{
    zwlr_output_power_manager_v1 as manager, zwlr_output_power_v1 as power,
};
use wm_idle::stages::IdleStagesState as _;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwlrOutputPowerManagerV1, _>(1, Data(()));
}

restricted!(manager::ZwlrOutputPowerManagerV1);

requests!(
    manager::ZwlrOutputPowerManagerV1,
    Data<()>,
    |state, _manager, request, _data, init| {
        if let manager::Request::GetOutputPower { id, output } = request {
            let output = crate::output::outputs::output_id(&output);
            let object = init.init(id, Data(output));

            if state.output_by_id(output).is_none() {
                object.failed();
                return;
            }

            object.mode(if !state.session.idle.outputs_off.contains(&output) {
                power::Mode::On
            } else {
                power::Mode::Off
            });
            state.session.idle.power_objects.push((object, output));
        }
    }
);

tracked_requests!(
    power::ZwlrOutputPowerV1,
    Data<u32>,
    |state, object, request, data, _init| {
        if let power::Request::SetMode { mode } = request
            && state
                .session
                .idle
                .power_objects
                .iter()
                .any(|(held, _)| held == object)
        {
            match mode {
                WEnum::Value(power::Mode::On) if !state.session.lock.locked() => {
                    state.set_output_power(data.0, true)
                }
                WEnum::Value(power::Mode::Off) if !state.session.lock.locked() => {
                    state.set_output_power(data.0, false)
                }
                WEnum::Value(power::Mode::On | power::Mode::Off) => {}
                _ => object.post_error(power::Error::InvalidMode, "unknown power mode"),
            }
        }
    }
);

pub(crate) fn forget_output_power(state: &mut State, id: u32) {
    state.session.idle.outputs_off.retain(|held| *held != id);
    state.session.idle.power_objects.retain(|(object, output)| {
        if *output == id {
            object.failed();
            return false;
        }

        object.is_alive()
    });
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::render::direct::DirectState;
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
