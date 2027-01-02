//! Input delivery for the KMS session of `wm_backend_loop`, which is above this crate's
//! handlers.
use crate::input::caps::SeatCapsState as _;
use crate::input::input_devices::apply::DeviceApplyState as _;
use crate::input::input_devices::lifecycle::DeviceLifecycleState as _;
use crate::input::keys::KeyEntryState as _;
use crate::input::ownership::{OwnershipState as _, OwnershipStateApi as _};
use crate::output::effects::Effects;
use crate::state::State;
use stilra_input::Raw;
use stilra_sys::event::Poll;
use wayland_server::protocol::wl_pointer::ButtonState;
use wm_backend_loop::SeatHost;
use wm_core::trace::InputId;
use wm_input::devices::Spec;
use wm_kms::connectors::Connectors;
use wm_profile_report::frames::gauges;

impl SeatHost for Effects {
    type Connectors = Connectors;
    const CONNECTORS_TOKEN: u64 = wm_kms::connectors::TOKEN;

    fn watch_connectors(poll: &Poll) -> Connectors {
        Connectors::watch(poll)
    }

    fn connectors_changed(connectors: &mut Connectors, poll: &Poll) -> bool {
        connectors.changed(poll)
    }

    fn note_hotplug() {
        gauges::request(gauges::OUTPUT_HOTPLUG);
    }

    fn note_resume() {
        gauges::request(gauges::RESUME);
    }

    fn note_vt_switch() {
        gauges::request(gauges::VT_SWITCH);
    }

    #[inline]
    fn key(state: &mut State, time: u32, key: u32, down: bool) {
        state.key(time, key, down);
    }

    #[inline]
    fn key_from_device(
        state: &mut State,
        event: (u32, u32, bool),
        id: InputId,
        source: Option<u64>,
        num_lock: Option<bool>,
    ) {
        state.key_from_device(event, id, source, num_lock);
    }

    fn set_num_lock(state: &mut State, enabled: bool) {
        state.set_num_lock(enabled);
    }

    fn init_caps_lock(state: &mut State, read_led: impl FnOnce() -> Option<bool>) {
        state.init_caps_lock(read_led);
    }

    fn reset_input(state: &mut State) {
        state.reset_input();
    }

    #[inline]
    fn pointer_button(state: &mut State, time: u32, button: u32, pressed: ButtonState) {
        state.pointer_button(time, button, pressed);
    }

    #[inline]
    fn pointer_button_from_device(
        state: &mut State,
        time: u32,
        button: u32,
        pressed: ButtonState,
        source: Option<u64>,
    ) {
        state.pointer_button_from_device(time, button, pressed, source);
    }

    #[inline]
    fn pointer_relative(
        state: &mut State,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    ) {
        state.pointer_relative(time, delta, unaccelerated, source);
    }

    fn add_input_device(state: &mut State, name: &str, spec: Spec) -> usize {
        state.add_input_device(name, spec)
    }

    fn remove_input_device(state: &mut State, id: usize) {
        state.remove_input_device(id);
    }

    #[inline]
    fn device_records_from(state: &mut State, id: usize, records: &[Raw], monotonic: bool) {
        state.device_records_from(id, records, monotonic);
    }
}
