//! `zwlr_output_power_manager_v1`: tools such as `wlopm` turn the output off and on.

use super::*;
use wayland_protocols_wlr::output_power_management::v1::server::{
    zwlr_output_power_manager_v1 as manager, zwlr_output_power_v1 as power,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwlrOutputPowerManagerV1, _>(1, ());
}

global!(manager::ZwlrOutputPowerManagerV1);

requests!(
    manager::ZwlrOutputPowerManagerV1,
    (),
    |state, _manager, request, _data, init| {
        if let manager::Request::GetOutputPower { id, .. } = request {
            let object = init.init(id, ());
            object.mode(if state.idle.powered {
                power::Mode::On
            } else {
                power::Mode::Off
            });
            state.idle.power_objects.push(object);
        }
    }
);

requests!(
    power::ZwlrOutputPowerV1,
    (),
    |state, object, request, _data, _init| {
        if let power::Request::SetMode { mode } = request {
            match mode {
                WEnum::Value(power::Mode::On) => state.set_output_power(true),
                WEnum::Value(power::Mode::Off) => state.set_output_power(false),
                _ => object.post_error(power::Error::InvalidMode, "unknown power mode"),
            }
        }
    }
);
