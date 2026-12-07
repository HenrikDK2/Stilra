//! `zwlr_output_power_manager_v1`: tools such as `wlopm` turn the output off and on.

use crate::handlers::*;
use wayland_protocols_wlr::output_power_management::v1::server::{
    zwlr_output_power_manager_v1 as manager, zwlr_output_power_v1 as power,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwlrOutputPowerManagerV1, _>(1, ());
}

restricted!(manager::ZwlrOutputPowerManagerV1);

requests!(
    manager::ZwlrOutputPowerManagerV1,
    (),
    |state, _manager, request, _data, init| {
        if let manager::Request::GetOutputPower { id, output } = request {
            let output = crate::handlers::output::output_id(&output);
            let object = init.init(id, output);

            if state.output_by_id(output).is_none() {
                object.failed();
                return;
            }

            object.mode(if !state.idle.outputs_off.contains(&output) {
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
    u32,
    |state, object, request, data, _init| {
        if let power::Request::SetMode { mode } = request
            && state.idle.power_objects.contains(object)
        {
            match mode {
                WEnum::Value(power::Mode::On) => state.set_output_power(*data, true),
                WEnum::Value(power::Mode::Off) => state.set_output_power(*data, false),
                _ => object.post_error(power::Error::InvalidMode, "unknown power mode"),
            }
        }
    }
);

impl State {
    pub(crate) fn forget_output_power(&mut self, id: u32) {
        self.idle.outputs_off.retain(|held| *held != id);
        self.idle.power_objects.retain(|object| {
            if object.data::<u32>() == Some(&id) {
                object.failed();
                return false;
            }

            object.is_alive()
        });
    }
}
