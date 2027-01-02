//! What the session asks of the composition root: the output hooks and the delivery of
//! input, all static.
use stilra_input::Raw;
use stilra_sys::event::Poll;
use wayland_server::protocol::wl_pointer::ButtonState;
use wm_core_api::trace::InputId;
use wm_dispatch_base::output_cycle::OutputEffects;
use wm_input::devices::Spec;
use wm_state::State;

pub trait SeatHost: OutputEffects {
    /// The kernel's connector notices; `wm-kms` owns the watch.
    type Connectors;
    const CONNECTORS_TOKEN: u64;

    fn watch_connectors(poll: &Poll) -> Self::Connectors;
    fn connectors_changed(connectors: &mut Self::Connectors, poll: &Poll) -> bool;

    /// Recorder gauges for these events.
    fn note_hotplug();
    fn note_resume();
    fn note_vt_switch();

    fn key(state: &mut State, time: u32, key: u32, down: bool);

    fn key_from_device(
        state: &mut State,
        event: (u32, u32, bool),
        id: InputId,
        source: Option<u64>,
        num_lock: Option<bool>,
    );

    fn set_num_lock(state: &mut State, enabled: bool);
    fn init_caps_lock(state: &mut State, read_led: impl FnOnce() -> Option<bool>);
    fn reset_input(state: &mut State);
    fn pointer_button(state: &mut State, time: u32, button: u32, pressed: ButtonState);

    fn pointer_button_from_device(
        state: &mut State,
        time: u32,
        button: u32,
        pressed: ButtonState,
        source: Option<u64>,
    );

    fn pointer_relative(
        state: &mut State,
        time: u32,
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    );

    fn add_input_device(state: &mut State, name: &str, spec: Spec) -> usize;
    fn remove_input_device(state: &mut State, id: usize);
    fn device_records_from(state: &mut State, id: usize, records: &[Raw], monotonic: bool);
}
