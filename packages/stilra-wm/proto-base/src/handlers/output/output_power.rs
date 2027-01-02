//! `zwlr_output_power_manager_v1`: tools such as `wlopm` turn the output off and on.

use crate::handlers::*;
use crate::user_data::Data;
use wayland_protocols_wlr::output_power_management::v1::server::{
    zwlr_output_power_manager_v1 as manager, zwlr_output_power_v1 as power,
};
use wm_idle::stages::IdleStagesState as _;
use wm_links::contracts::OutputGlobalsState as _;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwlrOutputPowerManagerV1, _>(1, Data(()));
}

restricted!(manager::ZwlrOutputPowerManagerV1);

requests!(
    manager::ZwlrOutputPowerManagerV1,
    Data<()>,
    |state, _manager, request, _data, init| {
        if let manager::Request::GetOutputPower { id, output } = request {
            let output = wm_dispatch_base::output_globals::output_id(&output);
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

pub fn forget_output_power(state: &mut State, id: u32) {
    state.session.idle.outputs_off.retain(|held| *held != id);
    state.session.idle.power_objects.retain(|(object, output)| {
        if *output == id {
            object.failed();
            return false;
        }

        object.is_alive()
    });
}

/// A power resource of `client` for output `output`, for the whole-compositor tests.
#[cfg(feature = "unit-tests")]
pub fn test_power(
    client: &Client,
    display: &DisplayHandle,
    output: u32,
) -> Option<power::ZwlrOutputPowerV1> {
    client
        .create_resource::<power::ZwlrOutputPowerV1, _, State>(display, 1, Data(output))
        .ok()
}

/// Runs the destructor of `power`, for the whole-compositor tests.
#[cfg(feature = "unit-tests")]
pub fn destroy_test_power(
    state: &mut State,
    client: wayland_server::backend::ClientId,
    power: &power::ZwlrOutputPowerV1,
) {
    <State as Dispatch<power::ZwlrOutputPowerV1, _>>::destroyed(state, client, power, &Data(0));
}
